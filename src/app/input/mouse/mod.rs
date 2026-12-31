//! Mouse input over terminals: selection, mouse reporting, wheel scrolling and links. On
//! touch screens a finger is not a mouse: a swipe up or down scrolls (and flings on after
//! the finger lifts), a swipe sideways is left to `swipe.rs` (it switches tabs), a long press
//! selects a word (and a following drag extends it), and a tap focuses (and clicks in
//! programs that take the mouse, or with Ctrl armed on the keyboard button, opens a link).
//! Lifting the finger after a long press shows the edit menu (`edit_menu.rs`: Copy, Paste,
//! Select All, Open, Search), as text fields on a touch screen do; a mouse gets a smaller one
//! after a drag or a double or triple click, and on a right click over the selection.
//!
//! An agent's pane is selected in by a mouse though the agent takes the mouse: a drag or a
//! double or triple click selects here (and a right click on that selection opens the menu),
//! and only a plain click reaches the program, on release. Other programs that take the mouse
//! get it all; Shift selects in them.
//!
//! Start at `App::handle_mouse` here, the per-frame entry point. The children: `click.rs` (a
//! button pressed, dragged, released), `touch.rs` (fingers), `scroll.rs` (wheel and
//! scrollback), `hover.rs` (links under the pointer), `tests.rs`.

mod click;
mod hover;
mod scroll;
#[cfg(test)]
mod tests;
mod touch;

use std::time::Instant;

use egui::{CursorIcon, Event, Modifiers, Pos2, Rect};

use crate::pane::PaneId;
use crate::terminal::input::{MouseAction, MouseButton};
use alacritty_terminal::term::TermMode;

use crate::app::App;
use crate::app::actions::Action;
use crate::app::input::mouse::click::{HeldClick, report_mouse};
use crate::app::input::mouse::touch::{TouchFling, TouchPress};
use crate::app::input::pointer_events;

#[cfg(test)]
pub(in crate::app) use hover::LINK_LOOKUPS;

#[derive(Default)]
pub(in crate::app) struct MouseState {
    /// Pane receiving drag/release events, with its terminal rect.
    capture: Option<(PaneId, Rect)>,
    /// Button held while reporting to the program, or `None` if we're selecting text.
    reporting: Option<MouseButton>,
    /// The press being held back from an agent that takes the mouse.
    held_click: Option<HeldClick>,
    last_cell: (usize, usize),
    moved: bool,
    last_click: Option<(Instant, Pos2, u8)>,
    click_count: u8,
    /// A two-finger pinch is (or was, until every finger lifts) in progress: the finger that
    /// arrived as a pointer press must not select or click.
    pinching: bool,
    /// A finger down on a terminal (touch screens).
    touch: Option<TouchPress>,
    /// Scrolling on after a swipe.
    fling: Option<TouchFling>,
    /// The note pane a finger went down on: its edit menu hides while it is down.
    pub(in crate::app) note_finger: Option<PaneId>,
}

impl MouseState {
    /// A two-finger pinch is in progress.
    pub(in crate::app) fn pinching(&self) -> bool {
        self.pinching
    }

    /// A finger is down on a terminal, or a press is being tracked.
    pub(in crate::app) fn finger_down(&self) -> bool {
        self.touch.is_some() || self.capture.is_some()
    }
}

impl App {
    pub(in crate::app) fn handle_mouse(&mut self, ctx: &egui::Context) {
        self.schedule_search_rescan(ctx);
        let (events, hover) = ctx.input(|i| (pointer_events(i), i.pointer.hover_pos()));
        if self.track_pinch(ctx) {
            return;
        }
        // A pane is being dragged by its header: the terminals under it don't see the pointer.
        if self.input.pane_drag.is_some() {
            self.input.mouse.touch = None;
            self.input.mouse.fling = None;
            return;
        }
        // A dialog is on top (the delete confirmation): it gets the pointer, not the terminals.
        if ctx.memory(|m| m.top_modal_layer()).is_some() {
            self.cancel_press();
            return;
        }
        self.tick_touch(ctx);
        for event in events {
            match event {
                Event::PointerButton { pos, button, pressed: true, modifiers } => self.on_press(ctx, pos, button, modifiers),
                Event::PointerMoved(pos) => self.on_move(ctx, pos),
                Event::PointerButton { pos, button, pressed: false, modifiers } => self.on_release(ctx, pos, button, modifiers),
                Event::MouseWheel { unit, delta, modifiers } => {
                    if let (false, Some(pos)) = (modifiers.command, hover) {
                        self.on_wheel(pos, unit, delta, modifiers);
                    }
                }
                _ => {}
            }
        }
        self.show_edit_menu(ctx);
        self.update_hover_link(ctx, hover);
        self.update_pointer_cursor(ctx, hover);
    }

    /// Start or end ignoring the pointer for a pinch. Returns true while it is ignored.
    fn track_pinch(&mut self, ctx: &egui::Context) -> bool {
        let (multi, touching) = ctx.input(|i| (i.multi_touch().is_some(), i.any_touches()));
        if multi && !self.input.mouse.pinching {
            self.input.mouse.pinching = true;
            self.cancel_press();
            self.pending.push(Action::CancelPaneDrag);
        } else if !touching {
            self.input.mouse.pinching = false;
        }
        self.input.mouse.pinching
    }

    /// Forget the current press: clear the selection it started, or, if it was reported to
    /// the program, report its release now (the real one will be ignored).
    fn cancel_press(&mut self) {
        self.input.mouse.touch = None;
        self.input.mouse.fling = None;
        // Nothing was reported for a held click, so there is nothing to release.
        self.input.mouse.held_click = None;
        let Some((id, _)) = self.input.mouse.capture.take() else { return };
        let Some(t) = self.panes.terminal_mut(id) else { return };
        if let Some(btn) = self.input.mouse.reporting.take() {
            let mode = *t.term.lock().mode();
            let (col, line) = self.input.mouse.last_cell;
            report_mouse(t, MouseAction::Release, btn, (col, line), Modifiers::NONE, mode);
        } else {
            t.term.lock().selection = None;
        }
    }

    /// The terminal under `pos`, with its content rect: the topmost, as a pinned card easing to
    /// its place covers the pane beside it for a moment.
    pub(in crate::app) fn terminal_at(&self, pos: Pos2) -> Option<(PaneId, Rect)> {
        let shows = |id: PaneId| self.frame.term_views.iter().all(|(v, r)| *v != id || r.contains(pos));
        self.frame.term_rects.iter().rev().find(|(id, r)| r.contains(pos) && shows(*id)).copied()
    }

    /// Terminal `id`'s content rect now, or `held`, the one it had at the press, if it isn't
    /// drawn: a pinned card may have moved since.
    fn rect_now(&self, id: PaneId, held: Rect) -> Rect {
        self.frame.term_rects.iter().find(|(p, _)| *p == id).map_or(held, |(_, r)| *r)
    }

    /// A text cursor over terminals, unless the program handles the mouse itself.
    fn update_pointer_cursor(&self, ctx: &egui::Context, hover: Option<Pos2>) {
        if self.input.hover_link.is_some() {
            return;
        }
        let Some((id, _)) = hover.and_then(|pos| self.terminal_at(pos)) else { return };
        let mouse_mode = self.panes.terminal(id).is_some_and(|t| t.term.lock().mode().intersects(TermMode::MOUSE_MODE));
        if !mouse_mode {
            ctx.set_cursor_icon(CursorIcon::Text);
        }
    }
}
