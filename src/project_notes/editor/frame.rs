//! A frame of the editor ([`Editor::show`]): lay the text out if anything changed, let the pointer
//! act on it, scroll, and paint; and keeping one char where it was when the zoom changes.

use egui::{Painter, Rect, Sense, Ui};

use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::model::reveal::Reveal;
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::view::{self, Arrows, Layout, LayoutKey};
use crate::project_notes::editor::{Editor, EditorArgs, EditorOutput};
use crate::project_notes::merge::{self, Line};
use crate::ui::motion::scroll::ScrollView;
use crate::ui::theme::Theme;
use std::collections::HashSet;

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
        let line = self.caret.line;
        self.under_table = self.under_table.filter(|id| focused && self.anchor.is_none() && self.ids[line] == *id);
        if self.under_table.is_some() && !kinds[line].is_table() {
            let mut above = (0..line).rev().take_while(|&l| kinds[l].is_table());
            reveal.tables.extend(above.find(|&l| kinds[l] == LineKind::TableHead));
        }
        // Text stays still under a pointer that selects: what syntax shows changes on release. So does
        // whether a table is open, under any press: it moves the lines below.
        if self.drag != Drag::None
            && let Some((last, _)) = self.view.as_ref().filter(|(k, _)| k.edits == self.edits || self.touch.rebase)
        {
            // By id: a merge may have moved the lines.
            let moved = |line: usize| self.view_ids.get(line).and_then(|id| self.ids.iter().position(|i| i == id));
            if matches!(self.drag, Drag::Text | Drag::Held) {
                reveal.inline = last.reveal.inline.clone().and_then(|(line, cols)| Some((moved(line)?, cols)));
            }
            reveal.tables = last.reveal.tables.iter().filter_map(|&l| moved(l)).collect();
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
        let anchor = self.table_anchor(&key);
        self.view = Some((key, layout));
        self.view_ids.clone_from(&self.ids);
        if let Some((pos, dy)) = anchor {
            self.keep_anchored(pos, dy);
        }
    }

    /// A table is not as high open as closed. When the layout for `key` opens or closes one: the
    /// char to keep in place, and where its row's top is below the top of the view. It is the
    /// caret when that is on screen, else the char at the top of the view.
    fn table_anchor(&self, key: &LayoutKey) -> Option<(Pos, f32)> {
        let (last, lay) = self.view.as_ref()?;
        let open = |k: &LayoutKey, ids: &[u64]| -> Vec<Option<u64>> { k.reveal.tables.iter().map(|&l| ids.get(l).copied()).collect() };
        if (last.zoom, last.width) != (key.zoom, key.width) || open(last, &self.view_ids) == open(key, &self.ids) {
            return None;
        }
        let dy = |p: Pos| lay.caret_rect(p.line, p.col).min.y - self.scroll.pos;
        // An edit can have moved the caret in its line, or to a new one: then it is the start of
        // its line, or of the nearest one above that was there before.
        let caret = if last.edits == key.edits {
            Some((self.caret, self.caret))
        } else {
            let was = |line: usize| self.view_ids.iter().position(|id| *id == self.ids[line]);
            (0..=self.caret.line).rev().find_map(|line| {
                let old = was(line)?;
                // Pushed down by new lines alone (Enter at its start): the first of those is there now.
                let pushed = old < line && (old..line).all(|l| was(l).is_none());
                Some((Pos::new(old, 0), Pos::new(if pushed { old } else { line }, 0)))
            })
        };
        if let Some((old, new)) = caret.filter(|(old, _)| (0.0..self.view_h).contains(&dy(*old))) {
            return Some((new, dy(old)));
        }
        let top = lay.at(0.0, self.scroll.pos)?;
        let id = self.view_ids.get(top.line)?;
        let line = self.ids.iter().position(|i| i == id)?;
        Some((Pos::new(line, top.col), dy(top)))
    }

    /// Before `merged`, whose lines have `ids`, replaces the text: note the char the next frame
    /// keeps where it is on screen. It is the caret when that is in view (or dragging a
    /// selection), else the char at the top of the view, or of the next line that stays. At the
    /// very top of the note, without the caret in a focused view, the view stays at the top.
    pub(super) fn hold_view(&mut self, merged: &[Line], ids: &[u64]) {
        let Some((_, lay)) = &self.view else { return };
        let dragging = matches!(self.drag, Drag::Text | Drag::Held);
        let kept: HashSet<u64> = ids.iter().copied().collect();
        // Where a line of the last layout is now, if it stays.
        let now = |line: usize| self.view_ids.get(line).filter(|id| kept.contains(id)).and_then(|id| self.ids.iter().position(|i| i == id));
        let dy = |line: usize, col: usize| lay.caret_rect(line, col).min.y - self.scroll.pos;
        let caret = self.view_ids.iter().position(|id| *id == self.ids[self.caret.line]).map(|line| (line, self.caret));
        let in_view = |line: usize, col: usize| (0.0..self.view_h).contains(&dy(line, col));
        let at_caret =
            caret.filter(|&(line, p)| now(line).is_some() && (dragging || in_view(line, p.col) && (self.focused || self.scroll.pos > 0.0)));
        let (shown, at) = match at_caret {
            Some(found) => found,
            None if self.scroll.pos <= 0.0 => return,
            None => {
                let Some(top) = lay.at(0.0, self.scroll.pos) else { return };
                let Some((line, here)) = (top.line..self.view_ids.len()).find_map(|l| Some((l, now(l)?))) else { return };
                (line, Pos::new(here, if line == top.line { top.col } else { 0 }))
            }
        };
        let (line, col) = merge::place(&self.lines, merged, at.line, at.col);
        // A second change before the frame keeps the first one's, while its line stays.
        if self.held.is_none_or(|(id, ..)| !kept.contains(&id)) {
            self.held = Some((ids[line], col, dy(shown, at.col)));
        }
    }

    /// Scroll so that what [`hold_view`](Self::hold_view) noted is where it was, a fling or an
    /// eased jump going on.
    fn keep_held(&mut self) {
        let Some((id, col, dy)) = self.held.take() else { return };
        let Some((_, lay)) = &self.view else { return };
        if let Some(line) = self.ids.iter().position(|i| *i == id) {
            let top = lay.caret_rect(line, col.min(model::line_len(&self.lines, line))).min.y;
            let by = top - dy - self.scroll.pos;
            // (Not for what rounding leaves.)
            if by.abs() > 0.01 {
                self.scroll.shift(by);
            }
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
        self.focused = args.focused;
        let resp = ui.interact(rect, args.id, Sense::click_and_drag());
        // A merged change has its own anchor: the last layout isn't of this text.
        let anchor = if self.held.is_some() { None } else { self.zoom_anchor(ui, rect, zoom) };
        self.lay_out(&p, rect.width(), t, args.focused, zoom);
        if let Some((pos, dy)) = anchor {
            self.keep_anchored(pos, dy);
        }
        self.keep_held();
        let run = self.block_buttons(ui, rect, args.touch, &resp);
        self.links.ctrl = args.ctrl;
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
