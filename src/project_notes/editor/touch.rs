//! Selecting with a finger or a mouse, and what the floating edit menu needs of the editor:
//! a held finger takes the word under it and, moving on without lifting, extends the
//! selection by whole words (scrolling when it nears the pane's top or bottom edge, as the
//! terminal's does); lifting asks for the menu. A mouse drag, a double click (word), a triple
//! click (line) and a right click over a selection ask for it too, in the smaller style. The
//! menu itself is the app's (`app/input/edit_menu.rs`); this file only says when, and keeps
//! where the selection was last painted.

use egui::{Pos2, Rect, Ui, Vec2};

use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::view::{Hit, Layout};
use crate::project_notes::editor::{Drag, Editor};
use crate::ui::edit_menu::MenuStyle;

/// How near the pane's top or bottom edge a held finger starts scrolling (points).
const EDGE: f32 = 36.0;
/// How fast it scrolls with the finger at the edge or beyond it (points a second).
const SCROLL_SPEED: f32 = 600.0;
/// The most one frame's time counts for the scroll (seconds).
const MAX_DT: f32 = 0.1;

/// What selecting by touch or mouse keeps between frames.
#[derive(Default)]
pub struct Touch {
    /// The word a long press took (its ends): moving on extends from it.
    word: Option<(Pos, Pos)>,
    /// A mouse drag moved while its button was down.
    dragged: bool,
    /// A long press on empty space: where, in column coordinates, so the menu has a place
    /// to point at though nothing is selected.
    point: Option<Vec2>,
    /// The selection (or that point) on screen as last painted, clipped to the editor.
    selection: Option<Rect>,
    /// The menu to ask the app for, taken by [`Editor::show`]'s output.
    pub menu: Option<MenuStyle>,
}

impl Editor {
    /// Whether something is selected.
    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    /// Select nothing (the caret stays).
    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.touch.point = None;
    }

    /// Select everything.
    pub fn select_all(&mut self) {
        self.touch.point = None;
        self.anchor = Some(Pos::new(0, 0)).filter(|a| *a != self.end());
        self.caret = self.end();
        self.typing = false;
    }

    /// Select the caret's line (without its newline); nothing on an empty one.
    pub fn select_line(&mut self) {
        self.touch.point = None;
        let line = self.caret.line.min(self.lines.len() - 1);
        let len = model::line_len(&self.lines, line);
        self.anchor = Some(Pos::new(line, 0)).filter(|_| len > 0);
        self.caret = Pos::new(line, len);
        self.typing = false;
    }

    /// Where the selection is on screen, as last painted (after a long press on empty space,
    /// where it was); `None` when there is nothing, or it is all scrolled out of view.
    pub fn selection_rect(&self) -> Option<Rect> {
        self.touch.selection
    }

    /// Remember where the selection is on screen: the frame's painted `origin` of the column.
    pub(super) fn note_selection_rect(&mut self, rect: Rect, origin: Pos2, shown: bool) {
        let rects = match (self.selection(), self.layout()) {
            (Some((a, b)), Some(lay)) if shown => lay.selection_rects(a, b),
            _ => Vec::new(),
        };
        let mut union = rects.into_iter().reduce(|a, b| a.union(b)).map(|r| r.translate(origin.to_vec2()));
        if union.is_none() && shown {
            union = self.touch.point.map(|p| Rect::from_center_size(origin + p, Vec2::splat(2.0)));
        }
        self.touch.selection = union.filter(|r| r.intersects(rect)).map(|r| r.intersect(rect));
    }

    /// Ask the app for the edit menu.
    fn ask_menu(&mut self, style: MenuStyle) {
        self.touch.menu = Some(style);
    }

    /// Whether column point `at` is below the last line that takes room.
    fn below_text(lay: &Layout, at: Vec2) -> bool {
        lay.lines.iter().rev().find(|v| !v.hidden).is_none_or(|v| at.y > v.top + v.height)
    }

    /// A finger held on `hit` (at `at`, in column coordinates): take the word under it, or on
    /// empty space past the last line select nothing (the menu still opens on lift).
    pub(super) fn hold_start(&mut self, hit: Option<Hit>, at: Option<Vec2>) {
        self.touch.word = None;
        self.touch.point = None;
        let empty = at.is_some_and(|a| self.layout().is_some_and(|l| Self::below_text(l, a)));
        if let Some(Hit::Text(pos)) = hit.filter(|_| !empty) {
            self.select_word(pos);
            self.touch.word = self.selection();
        } else if empty {
            self.anchor = None;
            self.touch.point = at;
        }
    }

    /// The held finger moved to `at` (column coordinates; `y` is its screen height): extend
    /// the selection by words from the one it took, and scroll when it is near an edge.
    pub(super) fn hold_drag(&mut self, ui: &Ui, rect: Rect, at: Option<Vec2>, y: Option<f32>) {
        if let (Some((first, last)), Some(at)) = (self.touch.word, at)
            && let Some(to) = self.layout().and_then(|l| l.at(at.x, at.y))
        {
            let word = model::word_at(&self.lines[to.line], to.col);
            let (anchor, caret) = if to < first { (last, Pos::new(to.line, word.start)) } else { (first, Pos::new(to.line, word.end)) };
            self.anchor = Some(anchor).filter(|a| *a != caret);
            self.caret = caret;
        }
        let Some(y) = y else { return };
        let depth = if y < rect.top() + EDGE {
            -(rect.top() + EDGE - y) / EDGE
        } else if y > rect.bottom() - EDGE {
            (y - (rect.bottom() - EDGE)) / EDGE
        } else {
            return;
        };
        let dt = ui.input(|i| i.stable_dt).min(MAX_DT);
        self.scroll.by(depth.clamp(-2.0, 2.0) * SCROLL_SPEED * dt);
        ui.ctx().request_repaint();
    }

    /// A mouse drag moved the caret.
    pub(super) fn mark_dragged(&mut self) {
        self.touch.dragged = true;
    }

    /// The button or finger is up: a finger that had selected asks for its menu, and so does
    /// a mouse drag that moved.
    pub(super) fn lifted(&mut self) {
        match self.drag {
            Drag::Held => self.ask_menu(MenuStyle::Touch),
            Drag::Text if self.touch.dragged && self.has_selection() => self.ask_menu(MenuStyle::Mouse),
            _ => {}
        }
        self.touch.dragged = false;
        self.touch.word = None;
    }

    /// Double and triple clicks and right clicks: the menu after a word (or a line, for a
    /// triple click) was selected, or over a selection that was right-clicked.
    pub(super) fn clicks(&mut self, resp: &egui::Response, hit: Option<Hit>, touching: bool) {
        // The edit menu floats over the text: a click on its buttons is not the editor's.
        if !resp.hovered() {
            return;
        }
        let style = if touching { MenuStyle::Touch } else { MenuStyle::Mouse };
        if resp.triple_clicked()
            && let Some(Hit::Text(pos)) = hit
        {
            self.move_to(pos, false);
            self.select_line();
            self.ask_menu(style);
        } else if resp.double_clicked() && self.has_selection() {
            self.ask_menu(style);
        } else if resp.secondary_clicked()
            && let (Some((a, b)), Some(Hit::Text(pos))) = (self.selection(), hit)
            && a <= pos
            && pos <= b
        {
            self.ask_menu(MenuStyle::Mouse);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_line_and_all_cover_the_text_without_the_newline() {
        let mut e = Editor::new("alpha beta\n\nsecond line");
        e.set_caret(0, 3);
        e.select_line();
        assert_eq!(e.copy().as_deref(), Some("alpha beta"));
        e.set_caret(1, 0);
        e.select_line();
        assert!(!e.has_selection(), "an empty line has nothing to select");
        e.select_all();
        assert_eq!(e.copy().as_deref(), Some("alpha beta\n\nsecond line"));
        assert!(e.has_selection());
    }

    #[test]
    fn selecting_all_of_an_empty_note_selects_nothing() {
        let mut e = Editor::new("");
        e.select_all();
        assert!(!e.has_selection());
    }

    #[test]
    fn cut_takes_the_selection_out() {
        let mut e = Editor::new("alpha beta");
        e.set_caret(0, 0);
        e.select_all();
        assert_eq!(e.cut().as_deref(), Some("alpha beta"));
        assert_eq!(e.text(), "");
    }
}
