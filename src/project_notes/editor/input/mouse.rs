//! The pointer over the editor, mouse or finger: [`Editor::mouse`] runs once a frame. A press is what
//! counts: a click acts on what the press was on, wherever that is by the release.

use egui::{CursorIcon, PointerButton, Pos2, Rect, Response, Ui, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::input::touch;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::view::Hit;
use crate::ui::motion::hold::pressed_and_held;

/// What the held mouse button is doing.
#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    None,
    /// It pressed text: moving selects.
    Text,
    /// It pressed a checkbox or a fold arrow: releasing ticks or folds.
    Box,
    /// A finger is down: a tap places the caret, a long press selects a word, and moving
    /// scrolls (the scroll view's, not ours).
    Finger,
    /// The finger's long press already took the word under it.
    Held,
    /// It opened a link: the rest of the press does nothing.
    Link,
}

/// A click on a fold arrow. Clicked again in the same place, it is the same arrow's, though a
/// marker that came to show there has moved it.
#[derive(Clone, Copy)]
pub struct FoldClick {
    at: Pos2,
    line: usize,
    /// Where the line was on screen, the pane, the zoom, and the edit count and `Folds::rev`
    /// after it: any change ends it.
    top: f32,
    pane: Rect,
    zoom: f32,
    edits: u64,
    folds: u64,
}

/// The pointer in one frame.
#[derive(Clone, Copy)]
struct Pointer {
    /// Where it is, on screen and in column coordinates, and what it is on.
    screen: Option<Pos2>,
    at: Option<Vec2>,
    hit: Option<Hit>,
    /// The primary button (or a finger) went down this frame, and is down.
    pressed: bool,
    down: bool,
    shift: bool,
    /// A finger is on the screen.
    touching: bool,
}

/// Whether a finger is on the screen, or was in this frame: a quick tap can come and go in one.
pub(super) fn touched(i: &egui::InputState) -> bool {
    i.any_touches() || i.events.iter().any(|e| matches!(e, egui::Event::Touch { .. }))
}

impl Editor {
    /// The mouse (and finger) for this frame: a press places the caret (or catches a checkbox), moving
    /// with it down selects, a double-click selects a word, a click on a box ticks it. A
    /// finger scrolls instead of selecting: a tap places the caret, a long press takes a word.
    /// Returns whether the text changed.
    pub(in crate::project_notes::editor) fn mouse(&mut self, ui: &Ui, rect: Rect, resp: &Response) -> bool {
        if self.buttons.swallows() || self.reading_mouse(ui, rect, resp) {
            return false;
        }
        let Some(left) = self.layout().map(|l| l.left) else { return false };
        if ui.input(|i| i.multi_touch().is_some()) {
            // A pinch selects nothing and moves no caret; a drag that was going ends.
            self.drag = Drag::None;
            return false;
        }
        let ptr = self.pointer(ui, rect, resp, left);
        self.hover(ui, resp, ptr.hit);
        self.pressed = self.pressed.filter(|(_, edits)| *edits == self.edits);
        let text = ptr.at.filter(|_| matches!(ptr.hit, Some(Hit::Text(_))));
        if self.link_click(ui, resp, text, ptr.pressed && !ptr.touching) {
            if !ptr.down {
                self.drag = Drag::None;
            }
            return false;
        }
        if ptr.pressed && resp.hovered() {
            self.link_press(ui, text.filter(|_| ptr.touching));
        }
        self.press_or_drag(ui, rect, resp, ptr);
        if resp.clicked() {
            self.clicked();
        }
        let mut changed = false;
        if !self.link_tap(ui, resp, ptr.screen) {
            let on = self.pressed.map(|(h, _)| h);
            self.click_text(resp, ptr.hit, on);
            self.clicks(resp, ptr.hit, ptr.touching);
            changed = self.click_marks(rect, resp, ptr.screen, on);
        }
        self.claim_gesture(ui.ctx());
        if !ptr.down {
            self.lifted();
            self.drag = Drag::None;
            self.pressed = None;
        }
        changed
    }

    /// Read the pointer. Where the last click on a fold arrow was, it is still on that arrow.
    fn pointer(&mut self, ui: &Ui, rect: Rect, resp: &Response, left: f32) -> Pointer {
        let (pointer, pressed, down, shift, touching) = ui.input(|i| {
            (i.pointer.interact_pos(), i.pointer.button_pressed(PointerButton::Primary), i.pointer.primary_down(), i.modifiers.shift, touched(i))
        });
        // A tap's release has no pointer left on some frames: the response kept where it was.
        let screen = resp.interact_pointer_pos().or(pointer);
        let at = screen.map(|p| Vec2::new(p.x - rect.left() - left, p.y - rect.top() + self.scroll.pos));
        let hit = at.and_then(|a| self.layout().and_then(|l| l.hit(a)));
        self.fold_click = self.fold_click.filter(|c| {
            (c.pane, c.edits, c.folds) == (rect, self.edits, self.folds.rev())
                && self.line_place(rect, c.line).is_some_and(|(top, zoom)| (top - c.top).abs() < 0.5 && zoom == c.zoom)
                && screen.is_none_or(|p| p.distance(c.at) <= touch::CLICK_REACH)
        });
        let hit = self.fold_click.filter(|_| screen.is_some()).map(|c| Hit::Fold(c.line)).or(hit);
        Pointer { screen, at, hit, pressed, down, shift, touching }
    }

    /// Where the top of `line` is on screen, and at what zoom.
    fn line_place(&self, rect: Rect, line: usize) -> Option<(f32, f32)> {
        let lay = self.layout()?;
        Some((rect.top() + lay.lines.get(line)?.top - self.scroll.pos, lay.zoom))
    }

    /// The line under the pointer, for its fold arrow, and the cursor.
    fn hover(&mut self, ui: &Ui, resp: &Response, hit: Option<Hit>) {
        self.hover_line = hit.filter(|_| resp.hovered()).map(|h| match h {
            Hit::Box(line) | Hit::Fold(line) | Hit::Dots(line) => line,
            Hit::Text(pos) => pos.line,
        });
        if resp.hovered() {
            let icon = if matches!(hit, Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_))) { CursorIcon::PointingHand } else { CursorIcon::Text };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    /// A press, or going on with what one started: a drag selects, a finger held takes a word.
    fn press_or_drag(&mut self, ui: &Ui, rect: Rect, resp: &Response, ptr: Pointer) {
        let Pointer { screen, at, hit, down, .. } = ptr;
        if ptr.pressed && resp.hovered() {
            self.press(ui.input(|i| i.time), ptr);
        } else if self.drag == Drag::Text && down && self.moved_past(screen, touch::DRAG_SLOP) {
            let to = at.and_then(|a| self.layout().and_then(|l| l.at(a.x, a.y)));
            if let Some(to) = to.filter(|to| *to != self.caret) {
                self.move_to(to, true);
                self.mark_dragged();
            }
        } else if self.drag == Drag::Held && down {
            self.hold_drag(ui, rect, at, screen);
        } else if self.drag == Drag::Finger && (pressed_and_held(resp) || resp.long_touched()) {
            // A long press selects the word under the finger, and the rest of the touch is
            // not a scroll.
            self.hold_start(hit, at, screen);
            self.scroll.pan.ignore();
            self.drag = Drag::Held;
        }
    }

    /// The button or a finger went down at `time`.
    fn press(&mut self, time: f64, ptr: Pointer) {
        self.pressed_at(ptr.screen);
        self.pressed = ptr.hit.map(|h| (h, self.edits));
        self.click_from(time, ptr.screen, ptr.hit);
        match ptr.hit {
            _ if ptr.touching => self.drag = Drag::Finger,
            Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_)) => self.drag = Drag::Box,
            Some(Hit::Text(pos)) => {
                self.drag = Drag::Text;
                self.move_to(pos, ptr.shift);
                // A Shift+click that selected asks for the menu, as a drag does.
                if ptr.shift && self.has_selection() {
                    self.mark_dragged();
                }
            }
            None => {}
        }
    }

    /// A double click takes a word, and a tap whose press was `on` text places the caret there.
    fn click_text(&mut self, resp: &Response, hit: Option<Hit>, on: Option<Hit>) {
        if resp.double_clicked()
            && on.is_some()
            && let Some(pos) = self.click_pos(hit)
        {
            self.select_word(pos);
        } else if resp.clicked()
            && self.drag == Drag::Finger
            && let Some(Hit::Text(pos)) = on
        {
            self.move_to(pos, false);
        }
    }

    /// A click whose press was `on` a checkbox ticks it, on a fold's arrow or dots folds or unfolds.
    /// Whether the text changed.
    fn click_marks(&mut self, rect: Rect, resp: &Response, screen: Option<Pos2>, on: Option<Hit>) -> bool {
        if !resp.clicked() || !matches!(self.drag, Drag::Box | Drag::Finger) {
            return false;
        }
        match on {
            Some(Hit::Box(line)) => return self.tick(line),
            Some(Hit::Fold(line)) => {
                let place = self.line_place(rect, line);
                self.toggle_fold(line);
                let (edits, folds) = (self.edits, self.folds.rev());
                self.fold_click = screen.zip(place).map(|(at, (top, zoom))| FoldClick { at, line, top, pane: rect, zoom, edits, folds });
            }
            Some(Hit::Dots(line)) => {
                self.toggle_fold(line);
                self.fold_click = None;
            }
            Some(Hit::Text(_)) | None => {}
        }
        false
    }

    /// Tick or untick the task on `line`; whether there was one.
    fn tick(&mut self, line: usize) -> bool {
        let before = self.snapshot();
        if !model::toggle_task(&mut self.lines, line) {
            return false;
        }
        self.push_undo(before);
        self.typing = false;
        self.changed = true;
        self.edits += 1;
        true
    }

    /// Select the word at `pos`.
    pub(super) fn select_word(&mut self, pos: Pos) {
        let word = model::word_at(&self.lines[pos.line], pos.col);
        self.anchor = Some(Pos::new(pos.line, word.start)).filter(|_| !word.is_empty());
        self.caret = Pos::new(pos.line, word.end);
        self.typing = false;
    }
}
