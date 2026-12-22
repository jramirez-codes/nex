//! Fingers on terminals: a long press selects, a swipe scrolls (and flings on), a tap
//! focuses, clicks or opens a link.

use std::time::Duration;

use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{Modifiers, Pos2, Rect, Vec2};

use crate::pane::PaneId;
use crate::render;
use crate::terminal::input::{self, MouseAction, MouseButton};

use crate::app::App;
use crate::app::input::press::LONG_PRESS;
use crate::app::input::swipe::TOUCH_SLOP;

/// A finger down on a terminal.
pub(super) struct TouchPress {
    pub(super) id: PaneId,
    pub(super) rect: Rect,
    pub(super) origin: Pos2,
    /// Where the finger was at the last move.
    pub(super) last: Pos2,
    pub(super) at: f64,
    /// The finger's speed at the last move, for a fling or a flick.
    pub(super) velocity: Vec2,
    pub(super) gesture: TouchGesture,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum TouchGesture {
    /// Down and not yet moved: may become a tap, a long press, a scroll or a swipe.
    Pending,
    /// Moving up or down: scrolls.
    Scrolling,
    /// Moving sideways: the terminal leaves it alone (it switches tabs, see `swipe.rs`).
    Swiping,
    /// Held: selecting (the selection is then driven as a mouse drag, through `capture`).
    Selecting,
}

/// A terminal scrolling on after a swipe: which pane, where, and the fling moving it.
pub(super) struct TouchFling {
    id: PaneId,
    rect: Rect,
    pos: Pos2,
    fling: crate::ui::Fling,
}

impl App {
    /// Each frame: turn a held finger into a selection, and move a fling on.
    pub(super) fn tick_touch(&mut self, ctx: &egui::Context) {
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.1)));
        if let Some(press) = self.input.mouse.touch.as_mut()
            && press.gesture == TouchGesture::Pending
        {
            let left = LONG_PRESS - (now - press.at);
            if left > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            } else {
                press.gesture = TouchGesture::Selecting;
                let (id, rect, origin) = (press.id, press.rect, press.origin);
                self.start_touch_selection(id, rect, origin);
            }
        }
        if let Some(f) = self.input.mouse.fling.as_mut() {
            let (id, rect, pos) = (f.id, f.rect, f.pos);
            let dy = f.fling.step(ctx, dt);
            let going = !f.fling.done();
            let lines_f = dy / self.pane_metrics(id).height;
            if !(going && self.scroll_pane(id, rect, pos, lines_f, Modifiers::NONE)) {
                self.input.mouse.fling = None;
            }
        }
    }

    /// A long press: select the word under the finger; moving on extends the selection, as
    /// a mouse drag does.
    fn start_touch_selection(&mut self, id: PaneId, rect: Rect, pos: Pos2) {
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal_mut(id) else { return };
        let (point, side, col, line) = render::point_at(pos, rect, m, t);
        t.term.lock().selection = Some(Selection::new(SelectionType::Semantic, point, side));
        self.input.mouse.capture = Some((id, rect));
        self.input.mouse.reporting = None;
        self.input.mouse.last_cell = (col, line);
        self.input.mouse.moved = false;
        // Not a plain click: the release keeps (and maybe copies) the word.
        self.input.mouse.click_count = 2;
    }

    /// A finger moving: decide whether it scrolls or swipes, then keep doing that.
    pub(super) fn on_touch_move(&mut self, ctx: &egui::Context, pos: Pos2) {
        let velocity = ctx.input(|i| i.pointer.velocity());
        let Some(press) = self.input.mouse.touch.as_mut() else { return };
        if press.gesture == TouchGesture::Pending {
            let d = pos - press.origin;
            if d.length() <= TOUCH_SLOP {
                return;
            }
            // The first clear direction decides, so a scroll that drifts sideways stays a scroll.
            press.gesture = if d.y.abs() >= d.x.abs() { TouchGesture::Scrolling } else { TouchGesture::Swiping };
        }
        press.velocity = velocity;
        let dy = pos.y - press.last.y;
        press.last = pos;
        if press.gesture == TouchGesture::Scrolling {
            let (id, rect) = (press.id, press.rect);
            let lines_f = dy / self.pane_metrics(id).height;
            self.scroll_pane(id, rect, pos, lines_f, Modifiers::NONE);
        }
    }

    /// A finger lifting: a tap, or the end of a scroll (which may fling on). With Ctrl
    /// armed on the keyboard button (a phone's Ctrl), a tap on a link in the focused pane
    /// opens it, as Ctrl+click does with a mouse, and uses the Ctrl up.
    pub(super) fn on_touch_release(&mut self, ctx: &egui::Context, press: TouchPress, pos: Pos2) {
        match press.gesture {
            TouchGesture::Pending => {
                if self.chrome.keyboard_button.ctrl_armed
                    && let Some(link) = self.link_at(press.id, press.rect, press.origin)
                {
                    self.chrome.keyboard_button.ctrl_armed = false;
                    (self.input.open_link)(link.uri.as_ref());
                    return;
                }
                self.close_edit_menu(false);
                let m = self.pane_metrics(press.id);
                let Some(t) = self.panes.terminal_mut(press.id) else { return };
                let mode = *t.term.lock().mode();
                if mode.intersects(TermMode::MOUSE_MODE) {
                    let (_, _, col, line) = render::point_at(press.origin, press.rect, m, t);
                    for action in [MouseAction::Press, MouseAction::Release] {
                        if let Some(b) = input::encode_mouse(action, MouseButton::Left, col, line, Modifiers::NONE, mode) {
                            t.write(b);
                        }
                    }
                } else {
                    t.term.lock().selection = None;
                }
            }
            TouchGesture::Scrolling => {
                let v = press.velocity.y;
                if let Some(fling) = crate::ui::Fling::start(ctx, v) {
                    self.input.mouse.fling = Some(TouchFling { id: press.id, rect: press.rect, pos, fling });
                }
            }
            TouchGesture::Swiping | TouchGesture::Selecting => {}
        }
    }
}
