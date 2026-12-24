//! A frame of the editor ([`Editor::show`]): lay the text out if anything changed, let the pointer
//! act on it, scroll, and paint; and keeping one char where it was when the zoom changes.

use egui::{Painter, Rect, Sense, Ui};

use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::model::reveal::Reveal;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::view::{self, Arrows, Layout, LayoutKey};
use crate::project_notes::editor::{Editor, EditorArgs, EditorOutput};
use crate::ui::motion::scroll::ScrollView;
use crate::ui::theme::Theme;

/// The space kept above and below the caret when it is scrolled into view.
const CARET_MARGIN: f32 = 12.0;

impl Editor {
    /// Lay out for this frame, unless last frame's layout still fits.
    fn lay_out(&mut self, p: &Painter, width: f32, t: &Theme, focused: bool, zoom: f32) {
        let kinds = model::classify(&self.lines);
        self.settle_folds(&kinds);
        // A note being read is all rendered: there is no caret in it.
        let focused = focused && self.reading.is_none();
        let mut reveal = Reveal::new(&self.lines, &kinds, self.caret, self.selection(), focused);
        // Text stays still under a pointer that selects: what syntax shows changes on release. So does
        // whether a table is open, under any press: it moves the lines below.
        if self.drag != Drag::None
            && let Some((last, _)) = self.view.as_ref().filter(|(k, _)| k.edits == self.edits)
        {
            if matches!(self.drag, Drag::Text | Drag::Held) {
                reveal.inline = last.reveal.inline.clone();
            }
            reveal.tables = last.reveal.tables.clone();
        }
        let key = LayoutKey {
            edits: self.edits,
            reveal,
            folds: self.folds.rev(),
            width: width.to_bits(),
            ppp: p.ctx().pixels_per_point().to_bits(),
            colors: [t.text, t.text_bright, t.text_dim, t.accent, t.green, t.red, t.yellow, t.blue, t.magenta, t.cyan],
            zoom: zoom.to_bits(),
            can_run: self.buttons.can_run(),
        };
        // Code colours that have arrived since the last layout are shown by a new one.
        let arrived = self.highlights.poll();
        if !arrived && self.view.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let layout = view::layout(p, &self.lines, &kinds, &key.reveal, &self.folds, t, width, zoom, &mut self.highlights, key.can_run);
        // A table is not as high open as closed: the caret, when it is on screen, stays where it was.
        let turned = |k: &LayoutKey| (k.edits, k.zoom, k.width) == (key.edits, key.zoom, key.width) && k.reveal.tables != key.reveal.tables;
        let was = self.view.as_ref().filter(|(k, _)| turned(k));
        let dy = was.map(|(_, l)| l.caret_rect(self.caret.line, self.caret.col).min.y - self.scroll.pos);
        self.view = Some((key, layout));
        if let Some(dy) = dy.filter(|dy| (0.0..self.view_h).contains(dy)) {
            self.keep_anchored(self.caret, dy);
        }
    }

    pub(super) fn layout(&self) -> Option<&Layout> {
        self.view.as_ref().map(|(_, l)| l)
    }

    /// Draw the editor into `rect` (scrolling inside it) and handle the mouse there: clicks
    /// place the caret, a click on a checkbox ticks it, and Ctrl+click or a tap opens a link
    /// ([`EditorOutput::open`]).
    pub fn show(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: EditorArgs) -> EditorOutput {
        let t = args.theme;
        let zoom = args.zoom;
        let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        self.view_h = rect.height();
        let resp = ui.interact(rect, args.id, Sense::click_and_drag());
        let anchor = self.zoom_anchor(ui, rect, zoom);
        self.lay_out(&p, rect.width(), t, args.focused, zoom);
        if let Some((pos, dy)) = anchor {
            self.keep_anchored(pos, dy);
        }
        let run = self.block_buttons(ui, rect, args.touch, &resp);
        let changed = self.mouse(ui, rect, &resp);
        self.refresh_find();
        self.lay_out(&p, rect.width(), t, args.focused, zoom);
        let room = self.follow_reading(ui, rect);
        let Some((_, lay)) = &self.view else { return EditorOutput::default() };
        let reveal = std::mem::take(&mut self.reveal_caret).then(|| {
            let r = lay.caret_rect(self.caret.line, self.caret.col);
            r.min.y - CARET_MARGIN..r.max.y + CARET_MARGIN
        });
        // A zoom keeps its anchor in place, and a pinch's fingers scroll nothing.
        let reveal = reveal.filter(|_| anchor.is_none());
        if ui.input(|i| i.multi_touch().is_some()) {
            self.scroll.pan.ignore();
        }
        self.scroll.update(ui, rect, lay.height + room, reveal);
        let origin = egui::Pos2::new(rect.left() + lay.left, rect.top() - self.scroll.pos);
        let editing = args.focused && self.reading.is_none();
        let selection = if editing { self.selection() } else { None };
        // The search field has the caret while it is open.
        let caret = (editing && self.find.is_none()).then_some(self.caret);
        self.paint_fresh(&p, origin, t);
        self.paint_reading_marks(&p, origin, t);
        let current = self.paint_matches(&p, lay, origin, t, selection);
        let (text_theme, selection) = match &current {
            Some((theme, found)) => (theme, Some(*found)),
            None => (t, selection),
        };
        let arrows = Arrows { hover: self.hover_line, touch: args.touch && self.reading.is_none() };
        view::paint(&p, lay, origin, text_theme, selection, caret, arrows);
        self.paint_reading_word(&p, origin, t);
        self.paint_block_buttons(&p, origin, t);
        self.scroll.scrollbar(ui, &p, rect, args.id.with("scrollbar"), lay.height + room);
        self.note_selection_rect(rect, origin, args.focused);
        self.note_buttons(ui, origin);
        self.follow_fresh(ui, rect, args.focused, args.animate);
        EditorOutput { changed, blinks: false, menu: self.touch.menu.take(), run, open: self.links.open.take() }
    }

    /// When `zoom` differs from the last layout's: the char to keep in place and where its row's top
    /// is below the top of `rect`. It is under the pinch's centre when two fingers are down inside
    /// `rect`, else the caret when that is on screen, else the char at the top of the view.
    fn zoom_anchor(&self, ui: &Ui, rect: Rect, zoom: f32) -> Option<(Pos, f32)> {
        let (key, lay) = self.view.as_ref()?;
        if key.zoom == zoom.to_bits() {
            return None;
        }
        let pinch = ui.input(|i| i.multi_touch()).map(|m| m.center_pos).filter(|c| rect.contains(*c));
        if let Some(c) = pinch {
            let pos = lay.at(0.0, self.scroll.pos + c.y - rect.top())?;
            return Some((pos, lay.caret_rect(pos.line, pos.col).min.y - self.scroll.pos));
        }
        let caret_dy = lay.caret_rect(self.caret.line, self.caret.col).min.y - self.scroll.pos;
        if (0.0..rect.height()).contains(&caret_dy) {
            return Some((self.caret, caret_dy));
        }
        let pos = lay.at(0.0, self.scroll.pos)?;
        Some((pos, lay.caret_rect(pos.line, pos.col).min.y - self.scroll.pos))
    }

    /// Scroll so that `pos` sits `dy` below the top of the view again, in the new layout.
    fn keep_anchored(&mut self, pos: Pos, dy: f32) {
        let Some((_, lay)) = &self.view else { return };
        let top = lay.caret_rect(pos.line, pos.col).min.y;
        let max = ScrollView::max_offset(lay.height, self.view_h);
        self.scroll.set((top - dy).clamp(0.0, max));
    }
}
