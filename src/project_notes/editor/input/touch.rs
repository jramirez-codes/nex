//! Selecting with a finger or a mouse, and what the floating edit menu needs of the editor:
//! a held finger takes the word under it and, moving on without lifting, extends the
//! selection by whole words (scrolling when it nears the pane's top or bottom edge, as the
//! terminal's does); lifting asks for the menu. A mouse drag, a double click (word), a triple
//! click (line) and a right click over a selection ask for it too, in the smaller style. The
//! menu itself is the app's (`app/input/edit_menu.rs`); this file only says when, and keeps
//! where the selection was last painted.

use egui::{Pos2, Rect, Ui, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::view::{Hit, Layout};
use crate::ui::overlays::edit_menu::MenuStyle;
use crate::ui::overlays::painted;

/// How near the pane's top or bottom edge a held finger starts scrolling (points).
const EDGE: f32 = 36.0;
/// How fast it scrolls with the finger at the edge or beyond it (points a second).
const SCROLL_SPEED: f32 = 600.0;
/// The most one frame's time counts for the scroll (seconds).
const MAX_DT: f32 = 0.1;
/// How far a held finger moves before it extends the selection or scrolls, and a pressed
/// mouse before it selects (points). Taking a word, or placing the caret, shows the line's
/// syntax and shifts its text under a pointer that hasn't moved.
const HOLD_SLOP: f32 = 8.0;
pub(super) const DRAG_SLOP: f32 = 3.0;
/// Presses this close in time (seconds) and place (points) are one run of clicks.
const CLICK_GAP: f64 = 0.6;
pub(in crate::project_notes::editor) const CLICK_REACH: f32 = 6.0;

/// The first press of a run of clicks: when the last of the run was, where, the edit count
/// then, and the text the first one was on.
struct Press {
    time: f64,
    pointer: Pos2,
    edits: u64,
    /// `None` when it was on an arrow, dots or a box: the run selects nothing.
    pos: Option<Pos>,
}

/// Where the editor says that a finger is selecting in it (see [`take_gesture_claim`]).
fn claim_id() -> egui::Id {
    egui::Id::new("note-selecting")
}

/// Whether a finger selected in a note since the last call: the touch is that selection's,
/// so the app gives it to no other gesture (a tab swipe).
pub fn take_gesture_claim(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(claim_id())).is_some()
}

/// What selecting by touch or mouse keeps between frames.
#[derive(Default)]
pub struct Touch {
    /// Where the pointer was pressed (or held), and whether it has since moved past the slop.
    origin: Option<Pos2>,
    moved: bool,
    /// A merge changed the text under the held pointer: moves are measured from where it is at
    /// the next frame.
    pub(in crate::project_notes::editor) rebase: bool,
    /// What a double or triple click acts on.
    first: Option<Press>,
    /// The word a long press took (its ends): moving on extends from it.
    pub(in crate::project_notes::editor) word: Option<(Pos, Pos)>,
    /// A mouse drag moved while its button was down.
    dragged: bool,
    /// A long press on empty space: where, in column coordinates, so the menu has a place
    /// to point at though nothing is selected, and the edit count then: an edit ends it, as a
    /// click does.
    point: Option<(Vec2, u64)>,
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

    /// Select nothing. The caret stays, or, folded away (everything was selected), goes to the end
    /// of the line in sight before it.
    pub fn clear_selection(&mut self) {
        self.caret = self.in_sight(self.caret);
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
        // (With everything selected, the caret can be folded away.)
        self.caret = self.in_sight(self.caret);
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

    /// Whether a finger's press now only closes the edit menu (over any pane) or clears a
    /// selection in sight: it is not also a tap on a button it lands on. While reading, the
    /// selection stays and has no menu.
    pub(in crate::project_notes::editor) fn press_closes_menu(&self, ui: &Ui) -> bool {
        let clears = || self.reading.is_none() && self.selection_rect().is_some();
        ui.input(super::mouse::touched) && (painted::shown(ui.ctx(), painted::EDIT_MENU) || clears())
    }

    /// Remember where the selection is on screen: the frame's painted `origin` of the column.
    pub(in crate::project_notes::editor) fn note_selection_rect(&mut self, rect: Rect, origin: Pos2, shown: bool) {
        let rects = match (self.selection(), self.layout()) {
            (Some((a, b)), Some(lay)) if shown => lay.selection_rects(a, b),
            _ => Vec::new(),
        };
        let mut union = rects.into_iter().reduce(|a, b| a.union(b)).map(|r| r.translate(origin.to_vec2()));
        if union.is_none() && shown {
            union = self.touch.point.filter(|(_, edits)| *edits == self.edits).map(|(p, _)| Rect::from_center_size(origin + p, Vec2::splat(2.0)));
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

    /// While a finger that selected is down (its lift included), the touch is the selection's.
    pub(super) fn claim_gesture(&self, ctx: &egui::Context) {
        if self.drag == Drag::Held {
            ctx.data_mut(|d| d.insert_temp(claim_id(), true));
        }
    }

    /// The pointer went down (or a finger was held) at `pointer`: what moves are measured from.
    pub(super) fn pressed_at(&mut self, pointer: Option<Pos2>) {
        self.touch.origin = pointer;
        self.touch.moved = false;
        self.touch.rebase = false;
    }

    /// A press on `hit` at `time`: the first of a run of clicks keeps its text position, since
    /// placing the caret shows the line's syntax and the later ones land on shifted text.
    pub(super) fn click_from(&mut self, time: f64, pointer: Option<Pos2>, hit: Option<Hit>) {
        let edits = self.edits;
        if let Some(run) = &mut self.touch.first
            // (A ticked box is an edit of the run's own.)
            && (run.edits == edits || run.pos.is_none())
            && time - run.time <= CLICK_GAP
            && pointer.is_some_and(|p| p.distance(run.pointer) <= CLICK_REACH)
        {
            run.time = time;
            return;
        }
        let pos = match hit {
            Some(Hit::Text(pos)) => Some(pos),
            _ => None,
        };
        self.touch.first = pointer.map(|pointer| Press { time, pointer, edits, pos });
    }

    /// The text a double or triple click on `hit` is meant for: what its first press was on.
    pub(super) fn click_pos(&self, hit: Option<Hit>) -> Option<Pos> {
        match hit {
            Some(Hit::Text(pos)) => self.touch.first.as_ref().filter(|f| f.edits == self.edits || f.pos.is_none()).map_or(Some(pos), |f| f.pos),
            _ => None,
        }
    }

    /// Whether the pointer, now at `pointer`, has been more than `slop` from where it was
    /// pressed, at any time since.
    pub(super) fn moved_past(&mut self, pointer: Option<Pos2>, slop: f32) -> bool {
        if self.touch.rebase && pointer.is_some() {
            self.pressed_at(pointer);
        }
        if let (Some(from), Some(to)) = (self.touch.origin, pointer) {
            self.touch.moved |= from.distance(to) > slop;
        }
        self.touch.moved
    }

    /// A finger held on `hit` (at `at`, in column coordinates; `pointer` on screen): take the
    /// word under it. On a blank line, or past the last line, select nothing and put the caret
    /// there (the end of that line, or of the note), so that a Paste goes in where pressed;
    /// the menu still opens on lift.
    pub(super) fn hold_start(&mut self, hit: Option<Hit>, at: Option<Vec2>, pointer: Option<Pos2>) {
        self.pressed_at(pointer);
        self.touch.word = None;
        self.touch.point = None;
        let Some(Hit::Text(pos)) = hit else { return };
        let below = at.is_some_and(|a| self.layout().is_some_and(|l| Self::below_text(l, a)));
        if !below && !self.lines[pos.line].trim().is_empty() {
            self.select_word(pos);
            self.touch.word = self.selection();
            return;
        }
        self.caret = if below { self.in_sight(self.end()) } else { Pos::new(pos.line, model::line_len(&self.lines, pos.line)) };
        self.anchor = None;
        self.typing = false;
        self.pref_x = None;
        self.touch.point = at.map(|at| (at, self.edits));
    }

    /// The held finger is at `at` (column coordinates; `pointer` on screen): once it has moved,
    /// extend the selection by words from the one it took, and scroll when it is near an edge.
    pub(super) fn hold_drag(&mut self, ui: &Ui, rect: Rect, at: Option<Vec2>, pointer: Option<Pos2>) {
        if !self.moved_past(pointer, HOLD_SLOP) {
            return;
        }
        // (The word was taken from a text that can have been reloaded since.)
        let word = self.touch.word.map(|(a, b)| (model::clamp(&self.lines, a), model::clamp(&self.lines, b)));
        if let (Some((first, last)), Some(at)) = (word, at)
            && let Some(to) = self.layout().and_then(|l| l.at(at.x, at.y))
        {
            let word = model::word_at(&self.lines[to.line], to.col);
            let (anchor, caret) = if to < first { (last, Pos::new(to.line, word.start)) } else { (first, Pos::new(to.line, word.end)) };
            self.anchor = Some(anchor).filter(|a| *a != caret);
            self.caret = caret;
        }
        let Some(y) = pointer.map(|p| p.y) else { return };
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

    /// A click or a tap: the menu of a long press on empty space is done with.
    pub(super) fn clicked(&mut self) {
        if self.drag != Drag::Held {
            self.touch.point = None;
        }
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
        // A finger's release has no touch left in the input: what its press was says so.
        let finger = touching || matches!(self.drag, Drag::Finger | Drag::Held);
        let style = if finger { MenuStyle::Touch } else { MenuStyle::Mouse };
        if resp.triple_clicked()
            && self.pressed.is_some()
            && let Some(pos) = self.click_pos(hit)
        {
            self.move_to(pos, false);
            self.select_line();
            self.ask_menu(style);
        } else if resp.double_clicked() && self.has_selection() && self.click_pos(hit).is_some() {
            self.ask_menu(style);
        } else if resp.secondary_clicked()
            // egui also reports a long touch as one: the lift asks for that menu.
            && !finger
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
    use egui::{Event, PointerButton, TouchDeviceId, TouchId, TouchPhase};

    use super::*;
    use crate::project_notes::editor::tests::Rig;

    fn laid_out(text: &str) -> (Rig, Editor) {
        let (mut rig, mut e) = (Rig::new(), Editor::new(text));
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        (rig, e)
    }

    /// Where col `col` of line `line` is on screen.
    fn spot(e: &Editor, line: usize, col: usize) -> Pos2 {
        let lay = e.layout().expect("a layout");
        let r = lay.caret_rect(line, col);
        Pos2::new(lay.left + r.min.x + 1.0, r.center().y - e.scroll.pos)
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    /// Put a finger down at `p` and hold it for `frames` frames of 0.05 s.
    fn hold(rig: &mut Rig, e: &mut Editor, p: Pos2, frames: usize) {
        let touch = Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase: TouchPhase::Start, pos: p, force: None };
        rig.frame(e, vec![touch, Event::PointerMoved(p), button(p, true)]);
        for _ in 0..frames {
            rig.frame(e, vec![]);
        }
    }

    fn lift(rig: &mut Rig, e: &mut Editor, p: Pos2) {
        let touch = Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase: TouchPhase::End, pos: p, force: None };
        rig.frame(e, vec![touch, button(p, false), Event::PointerGone]);
        rig.frame(e, vec![]);
    }

    /// Lines with syntax that shows once the caret is where it's pressed or near it; the line,
    /// the column pressed and the word there.
    const SHIFTING: [(&str, usize, usize, &str); 3] =
        [("top\none **bold** word", 1, 14, "word"), ("top\none **bold** word", 1, 8, "bold"), ("top\n# Plan", 1, 4, "Plan")];

    #[test]
    fn a_still_finger_takes_the_word_it_pressed_though_syntax_shows() {
        for (text, line, col, word) in SHIFTING {
            let (mut rig, mut e) = laid_out(text);
            let p = spot(&e, line, col);
            hold(&mut rig, &mut e, p, 40);
            assert_eq!(e.copy().as_deref(), Some(word), "{text:?} while held");
            lift(&mut rig, &mut e, p);
            assert_eq!(e.copy().as_deref(), Some(word), "{text:?} lifted");
        }
    }

    #[test]
    fn a_still_mouse_button_selects_nothing_though_syntax_shows() {
        for (text, line, col, _) in SHIFTING {
            let (mut rig, mut e) = laid_out(text);
            let p = spot(&e, line, col);
            rig.frame(&mut e, vec![Event::PointerMoved(p)]);
            rig.frame(&mut e, vec![button(p, true)]);
            for _ in 0..5 {
                rig.frame(&mut e, vec![]);
            }
            rig.frame(&mut e, vec![button(p, false)]);
            assert_eq!(e.copy(), None, "{text:?}");
        }
    }

    #[test]
    fn double_and_triple_clicks_take_what_the_first_press_was_on() {
        for (text, line, col, clicks, word) in [("top\n```\nfirst\nsecond\n```", 3, 2, 3, "second"), ("top\none **bold** word", 1, 14, 2, "word")] {
            let (mut rig, mut e) = laid_out(text);
            let p = spot(&e, line, col);
            for _ in 0..clicks {
                rig.click(&mut e, p);
            }
            assert_eq!(e.copy().as_deref(), Some(word), "{text:?}");
        }
    }

    #[test]
    fn a_still_hold_near_the_edge_scrolls_nothing_until_the_finger_moves() {
        let (mut rig, mut e) = laid_out(&"alpha beta\n".repeat(100));
        let lay = e.layout().expect("a layout");
        let p = Pos2::new(lay.left + 5.0, 585.0);
        hold(&mut rig, &mut e, p, 90);
        assert_eq!(e.scroll.pos, 0.0);
        assert_eq!(e.copy().as_deref(), Some("alpha"));
        let q = p + Vec2::new(20.0, 0.0);
        for _ in 0..10 {
            rig.frame(&mut e, vec![Event::PointerMoved(q)]);
        }
        assert!(e.scroll.pos > 0.0, "a moved finger at the edge scrolls");
    }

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
