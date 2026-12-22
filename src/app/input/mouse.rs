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

use std::time::{Duration, Instant};

use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{CursorIcon, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2};

use crate::pane::PaneId;
use crate::render;
use crate::terminal::Terminal;
use crate::terminal::input::{self, MouseAction, MouseButton};
use crate::terminal::search::{HoverKey, Link};
use crate::ui::edit_menu::MenuStyle;

use crate::app::App;
use crate::app::actions::Action;
use crate::app::input::press::LONG_PRESS;
use crate::app::input::swipe::TOUCH_SLOP;

/// Clicks closer together than this (in time and distance) count as a double/triple click.
const MULTI_CLICK_TIME: Duration = Duration::from_millis(400);
const MULTI_CLICK_DISTANCE: f32 = 6.0;
/// How far a held click must move to be a drag: a click that slips over a cell's edge is
/// still the program's.
const DRAG_SLOP: f32 = 4.0;

/// A press in an agent's pane, which nex selects with though the program takes the mouse:
/// what to click with, should nothing be selected by the time it is let go.
struct HeldClick {
    pos: Pos2,
    /// The cell pressed (column, line).
    cell: (usize, usize),
    modifiers: Modifiers,
}

/// What the `count`th click in a row selects by.
fn selection_type(count: u8, alt: bool) -> SelectionType {
    match count {
        1 if alt => SelectionType::Block,
        1 => SelectionType::Simple,
        2 => SelectionType::Semantic,
        _ => SelectionType::Lines,
    }
}

/// Start `held`'s selection in `t` again if it is gone: the terminal drops one when a line
/// under it is erased, as a working agent does to its status line again and again.
fn restore_selection(t: &Terminal, held: &HeldClick, count: u8, rect: Rect, m: render::CellMetrics) {
    let (point, side, ..) = render::point_at(held.pos, rect, m, t);
    t.term.lock().selection.get_or_insert_with(|| Selection::new(selection_type(count, held.modifiers.alt), point, side));
}

/// The cells selected in `t`, if any.
fn selected(t: &Terminal) -> Option<SelectionRange> {
    let term = t.term.lock();
    term.selection.as_ref()?.to_range(&term)
}

/// A finger down on a terminal.
struct TouchPress {
    id: PaneId,
    rect: Rect,
    origin: Pos2,
    /// Where the finger was at the last move.
    last: Pos2,
    at: f64,
    /// The finger's speed at the last move, for a fling or a flick.
    velocity: Vec2,
    gesture: TouchGesture,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum TouchGesture {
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
struct TouchFling {
    id: PaneId,
    rect: Rect,
    pos: Pos2,
    fling: crate::ui::Fling,
}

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
        let (events, hover) = ctx.input(|i| (super::pointer_events(i), i.pointer.hover_pos()));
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
            if let Some(b) = input::encode_mouse(MouseAction::Release, btn, col, line, Modifiers::NONE, mode) {
                t.write(b);
            }
        } else {
            t.term.lock().selection = None;
        }
    }

    /// The terminal under `pos`, with its content rect.
    pub(in crate::app) fn terminal_at(&self, pos: Pos2) -> Option<(PaneId, Rect)> {
        self.frame.term_rects.iter().find(|(_, r)| r.contains(pos)).copied()
    }

    /// A button press: open a Ctrl+clicked (Cmd+clicked on macOS) link, report it to the program, or start a selection.
    /// In an agent's pane, a left press starts a selection (and a right press on one opens the
    /// menu) though the program takes the mouse.
    fn on_press(&mut self, ctx: &egui::Context, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.input.mouse.note_finger = None;
        // Any press stops a fling, as a finger on a scrolling list does.
        self.input.mouse.fling = None;
        // The keyboard button floats over the terminal, and so does the edit menu: their
        // taps are their own.
        if self.chrome.keyboard_button.rect.is_some_and(|r| r.contains(pos)) || self.edit_menu_rect().is_some_and(|r| r.contains(pos)) {
            return;
        }
        // A mouse press elsewhere closes a note's menu and leaves its selection, so that a
        // right, triple or Shift click there gets its own menu (a finger's tap is the menu's).
        if !ctx.input(|i| i.any_touches()) && self.input.edit_menu.as_ref().is_some_and(|m| self.panes.note(m.pane).is_some()) {
            self.close_edit_menu(false);
        }
        if ctx.input(|i| i.any_touches()) {
            let mut cards = self.frame.card_rects.iter();
            self.input.mouse.note_finger = cards.find(|(id, r)| r.contains(pos) && self.panes.note(*id).is_some()).map(|(id, _)| *id);
        }
        let Some((id, rect)) = self.terminal_at(pos) else { return };
        // A finger decides what it is doing once it moves, is held, or lifts.
        if button == PointerButton::Primary && ctx.input(|i| i.any_touches()) {
            self.pending.push(Action::FocusPane(id));
            let at = ctx.input(|i| i.time);
            self.input.mouse.touch = Some(TouchPress { id, rect, origin: pos, last: pos, at, velocity: Vec2::ZERO, gesture: TouchGesture::Pending });
            return;
        }
        self.close_edit_menu(false);
        if modifiers.command
            && button == PointerButton::Primary
            && let Some((link_pane, link)) = &self.input.hover_link
            && *link_pane == id
        {
            (self.input.open_link)(link.uri.as_ref());
            return;
        }
        self.pending.push(Action::FocusPane(id));
        let m = self.pane_metrics(id);
        let agent = self.shows_agent(id);
        let Some(t) = self.panes.terminal_mut(id) else { return };
        let mode = *t.term.lock().mode();
        let (point, side, col, line) = render::point_at(pos, rect, m, t);
        self.input.mouse.capture = Some((id, rect));
        self.input.mouse.held_click = None;
        self.input.mouse.last_cell = (col, line);
        self.input.mouse.moved = false;

        let btn = match button {
            PointerButton::Primary => MouseButton::Left,
            PointerButton::Middle => MouseButton::Middle,
            PointerButton::Secondary => MouseButton::Right,
            _ => return,
        };
        let on_selection = btn == MouseButton::Right && selected(t).is_some_and(|r| r.contains(point));
        if mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift {
            // An agent's pane: nex keeps a left press, to select with, and a right one on its
            // own selection, if the menu that opens is on.
            if agent && btn == MouseButton::Left {
                self.input.mouse.held_click = Some(HeldClick { pos, cell: (col, line), modifiers });
            } else if !(agent && on_selection && self.cfg.selection_menu) {
                self.input.mouse.reporting = Some(btn);
                if let Some(b) = input::encode_mouse(MouseAction::Press, btn, col, line, modifiers, mode) {
                    t.write(b);
                }
                return;
            }
        }
        self.input.mouse.reporting = None;
        if btn != MouseButton::Left {
            self.input.mouse.capture = None;
            // A right click on the selection offers the edit menu, and leaves the selection.
            if on_selection {
                self.open_edit_menu(id, MenuStyle::Mouse);
            }
            return;
        }

        // Multi-click detection: double = word, triple = line.
        let now = Instant::now();
        let count = match self.input.mouse.last_click {
            Some((at, p, n)) if now - at < MULTI_CLICK_TIME && p.distance(pos) < MULTI_CLICK_DISTANCE => n % 3 + 1,
            _ => 1,
        };
        self.input.mouse.last_click = Some((now, pos, count));
        self.input.mouse.click_count = count;
        t.term.lock().selection = Some(Selection::new(selection_type(count, modifiers.alt), point, side));
    }

    /// Pointer motion: extend the selection or report a drag while a button is held, or report
    /// plain motion to programs that asked for it.
    fn on_move(&mut self, ctx: &egui::Context, pos: Pos2) {
        if self.input.mouse.touch.as_ref().is_some_and(|p| p.gesture != TouchGesture::Selecting) {
            self.on_touch_move(ctx, pos);
            return;
        }
        if let Some((id, rect)) = self.input.mouse.capture {
            self.on_drag(ctx, id, rect, pos);
            return;
        }
        // Plain motion reporting (no button held), e.g. for hover effects in TUIs.
        let Some((id, rect)) = self.terminal_at(pos) else { return };
        // Not while the edit menu is open over the pane, nor over an agent with something
        // selected: a program that redraws on hover would clear the selection before it is used.
        if self.input.edit_menu.as_ref().is_some_and(|m| m.pane == id && !m.closing) {
            return;
        }
        let m = self.pane_metrics(id);
        let agent = self.shows_agent(id);
        let Some(t) = self.panes.terminal_mut(id) else { return };
        let mode = *t.term.lock().mode();
        if !mode.contains(TermMode::MOUSE_MOTION) || (agent && selected(t).is_some()) {
            return;
        }
        let (_, _, col, line) = render::point_at(pos, rect, m, t);
        if (col, line) != self.input.mouse.last_cell {
            self.input.mouse.last_cell = (col, line);
            let mods = ctx.input(|i| i.modifiers);
            if let Some(b) = input::encode_mouse(MouseAction::Motion(None), MouseButton::Left, col, line, mods, mode) {
                t.write(b);
            }
        }
    }

    /// Motion with a button held in pane `id`.
    fn on_drag(&mut self, ctx: &egui::Context, id: PaneId, rect: Rect, pos: Pos2) {
        let mouse = &self.input.mouse;
        if !mouse.moved && mouse.held_click.as_ref().is_some_and(|c| c.pos.distance(pos) < DRAG_SLOP) {
            return;
        }
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal_mut(id) else { return };
        let (point, side, col, line) = render::point_at(pos, rect, m, t);
        let cell_changed = (col, line) != self.input.mouse.last_cell;
        self.input.mouse.last_cell = (col, line);

        if let Some(btn) = self.input.mouse.reporting {
            let mode = *t.term.lock().mode();
            if cell_changed && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                let mods = ctx.input(|i| i.modifiers);
                if let Some(b) = input::encode_mouse(MouseAction::Motion(Some(btn)), btn, col, line, mods, mode) {
                    t.write(b);
                }
            }
            return;
        }

        if cell_changed {
            self.input.mouse.moved = true;
        }
        // Auto-scroll when dragging past the top/bottom edge.
        if pos.y < rect.top() {
            t.scroll(1);
        } else if pos.y > rect.bottom() {
            t.scroll(-1);
        }
        if let Some(held) = &self.input.mouse.held_click {
            restore_selection(t, held, self.input.mouse.click_count, rect, m);
        }
        if let Some(sel) = t.term.lock().selection.as_mut() {
            sel.update(point, side);
        }
    }

    /// A button release: finish reporting, or finish (and maybe copy) the selection.
    fn on_release(&mut self, ctx: &egui::Context, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        // A finger tapping a note closes its menu (hidden while the finger was down, it can't
        // see the tap itself once faded); a menu this release opened stays.
        if let Some(pane) = self.input.mouse.note_finger.take()
            && ctx.input(|i| i.pointer.any_click())
            && self.input.edit_menu.as_ref().is_some_and(|m| m.pane == pane && !m.fresh)
        {
            self.close_edit_menu(false);
        }
        let touch = self.input.mouse.touch.take();
        if let Some(press) = touch.as_ref()
            && press.gesture != TouchGesture::Selecting
        {
            let press = touch.expect("checked above");
            self.on_touch_release(ctx, press, pos);
            return;
        }
        let Some((id, rect)) = self.input.mouse.capture.take() else { return };
        let held_click = self.input.mouse.held_click.take();
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal_mut(id) else { return };
        let mut mouse_menu = false;
        if let Some(btn) = self.input.mouse.reporting.take() {
            let mode = *t.term.lock().mode();
            let (_, _, col, line) = render::point_at(pos, rect, m, t);
            if let Some(b) = input::encode_mouse(MouseAction::Release, btn, col, line, modifiers, mode) {
                t.write(b);
            }
        } else if button == PointerButton::Primary {
            let (point, side, col, line) = render::point_at(pos, rect, m, t);
            let moved = self.input.mouse.moved;
            if let Some(held) = held_click.as_ref().filter(|_| moved) {
                // A redraw since the last move may have dropped the selection.
                restore_selection(t, held, self.input.mouse.click_count, rect, m);
                if let Some(sel) = t.term.lock().selection.as_mut() {
                    sel.update(point, side);
                }
            }
            let text = t.selection_text().filter(|s| !s.is_empty());
            // One held back is a click if let go where it was pressed, with nothing selected on
            // the way. A longer drag never is, whatever became of its selection.
            let click = match &held_click {
                Some(held) => (held.pos.distance(pos) < DRAG_SLOP || held.cell == (col, line)) && (!moved || text.is_none()),
                None => !moved,
            };
            if self.input.mouse.click_count == 1 && click {
                // A plain click (no drag) clears the selection.
                t.term.lock().selection = None;
                // One held back from an agent is clicked now, if it still takes the mouse.
                let mode = *t.term.lock().mode();
                if let Some(HeldClick { cell: (col, line), modifiers, .. }) = held_click
                    && mode.intersects(TermMode::MOUSE_MODE)
                {
                    for action in [MouseAction::Press, MouseAction::Release] {
                        if let Some(b) = input::encode_mouse(action, MouseButton::Left, col, line, modifiers, mode) {
                            t.write(b);
                        }
                    }
                }
            } else {
                // A drag, or a double or triple click, left a selection. One of an agent's blank
                // cells is dropped: it would only hold back the hover reports.
                if held_click.is_some() && text.is_none() {
                    t.term.lock().selection = None;
                }
                mouse_menu = text.is_some();
                if self.cfg.copy_on_select
                    && let Some(text) = text
                {
                    self.clipboard_toast(ctx, "Copied", &text);
                    ctx.copy_text(text);
                }
            }
        }
        // A long press ends: offer the edit menu over what it selected (a mouse's selection
        // gets the smaller one).
        if touch.is_some() {
            self.open_edit_menu(id, MenuStyle::Touch);
        } else if mouse_menu {
            self.open_edit_menu(id, MenuStyle::Mouse);
        }
    }

    /// Wheel scrolling: reported to mouse-aware programs, turned into arrow keys on the
    /// alternate screen (less, man), otherwise scrolls the scrollback.
    fn on_wheel(&mut self, pos: Pos2, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
        let Some((id, rect)) = self.terminal_at(pos) else { return };
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal(id) else { return };
        let lines_f = match unit {
            MouseWheelUnit::Point => delta.y / m.height,
            MouseWheelUnit::Line => delta.y * 3.0,
            MouseWheelUnit::Page => delta.y * t.size().lines as f32,
        };
        self.scroll_pane(id, rect, pos, lines_f, modifiers);
    }

    /// Scroll pane `id` by `lines_f` lines (positive shows older lines), as the wheel at
    /// `pos` would: reported to mouse-aware programs, turned into arrow keys on the
    /// alternate screen, otherwise through the scrollback. Returns false if the scrollback
    /// was already at its end (or the pane is gone).
    fn scroll_pane(&mut self, id: PaneId, rect: Rect, pos: Pos2, lines_f: f32, modifiers: Modifiers) -> bool {
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal_mut(id) else { return false };
        // Keep the fractional part so slow trackpad scrolls still add up to lines.
        t.scroll_accum += lines_f;
        let lines = t.scroll_accum.trunc() as i32;
        t.scroll_accum -= lines as f32;
        if lines == 0 {
            return true;
        }

        let mode = *t.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift {
            let (_, _, col, line) = render::point_at(pos, rect, m, t);
            let btn = if lines > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..lines.unsigned_abs() {
                if let Some(b) = input::encode_mouse(MouseAction::Press, btn, col, line, modifiers, mode) {
                    t.write(b);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !modifiers.shift {
            let seq: &[u8] = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            t.write(seq.repeat(lines.unsigned_abs() as usize));
        } else {
            let before = t.term.lock().grid().display_offset();
            t.scroll(lines);
            return t.term.lock().grid().display_offset() != before;
        }
        true
    }

    /// Each frame: turn a held finger into a selection, and move a fling on.
    fn tick_touch(&mut self, ctx: &egui::Context) {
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
    fn on_touch_move(&mut self, ctx: &egui::Context, pos: Pos2) {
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
    fn on_touch_release(&mut self, ctx: &egui::Context, press: TouchPress, pos: Pos2) {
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

    /// Ctrl+hover (Cmd on macOS): find the link under the pointer (drawn underlined, opened
    /// by Ctrl/Cmd+click).
    fn update_hover_link(&mut self, ctx: &egui::Context, hover: Option<Pos2>) {
        let ctrl = ctx.input(|i| i.modifiers.command);
        let previous = self.input.hover_link.as_ref().map(|(id, l)| (*id, l.range.clone()));
        self.input.hover_link = None;
        if let (true, Some(pos), None) = (ctrl, hover, self.input.mouse.capture)
            && let Some((id, rect)) = self.terminal_at(pos)
        {
            self.input.hover_link = self.link_at(id, rect, pos).map(|l| (id, l));
        }
        if self.input.hover_link.is_some() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if previous != self.input.hover_link.as_ref().map(|(id, l)| (*id, l.range.clone())) {
            ctx.request_repaint();
        }
    }

    /// The link (OSC 8 or a plain-text URL) at `pos` in terminal `id`, shown in `rect`. While
    /// the hovered cell, the scroll offset and the terminal's contents stay the same, the
    /// answer of the last lookup is reused: no lock, no regex.
    fn link_at(&mut self, id: PaneId, rect: Rect, pos: Pos2) -> Option<Link> {
        let m = self.pane_metrics(id);
        let t = self.panes.terminal(id)?;
        let key = t.drawn_display_offset().map(|display_offset| HoverKey {
            pane: id,
            cell: {
                let (.., col, line) = render::point_in(pos, rect, m, t.size(), 0);
                (col, line)
            },
            display_offset,
            grid: (t.size().cols, t.size().lines),
            generation: t.generation,
        });
        if let Some(key) = &key
            && let Some(answer) = self.input.links.cached(key)
        {
            return answer;
        }
        #[cfg(test)]
        LINK_LOOKUPS.with(|n| n.set(n.get() + 1));
        let term = t.term.lock();
        let (point, ..) = render::point_in(pos, rect, m, t.size(), term.grid().display_offset());
        let link = self.input.links.link_at(&term, point);
        drop(term);
        if let Some(key) = key {
            self.input.links.remember(key, link.clone());
        }
        link
    }

    /// Search results held back while output streams: draw a frame when they're due. Read
    /// after drawing, whose search refresh is what holds them back, and only while the
    /// searched pane is drawn: that drawing is what searches again (a hidden or closed pane's
    /// results would otherwise ask for frames forever).
    fn schedule_search_rescan(&self, ctx: &egui::Context) {
        if let Some(s) = &self.input.search
            && self.frame.term_rects.iter().any(|(id, _)| *id == s.pane)
            && let Some(due) = s.rescan_due()
        {
            ctx.request_repaint_after(due);
        }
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

#[cfg(test)]
thread_local! {
    /// How many times [`App::link_at`] went past its cache (to the lock and the regex).
    pub(in crate::app) static LINK_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held-back search results ask for a frame only while the searched pane is drawn: a
    /// hidden or closed pane would never rescan, so it would ask forever.
    #[test]
    fn held_back_search_results_repaint_only_while_their_pane_is_drawn() {
        // A program that stays quiet, so its output asks for no frames of its own.
        let cfg = crate::config::Config { command: Some("sleep 1000".into()), ..Default::default() };
        let mut h = crate::app::tests::TestApp::new(cfg, crate::app::tests::DESKTOP);
        h.frames(5);
        let (id, _) = *h.app.frame.term_rects.first().expect("no terminal shown");
        let mut search = crate::terminal::search::Search::new(id);
        search.query = "x".into();
        {
            let t = h.app.panes.terminal(id).unwrap();
            let term = t.term.lock();
            search.refresh(&term, 1);
            search.refresh(&term, 2);
        }
        assert!(search.rescan_due().is_some(), "output right after a scan is held back");
        h.app.input.search = Some(search);

        // The delay of the next frame asked for by a pass that only schedules the rescan.
        let rescan_asked = |h: &mut crate::app::tests::TestApp| {
            let app = &mut h.app;
            let out = h.ctx.run(Default::default(), |ctx| app.schedule_search_rescan(ctx));
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay <= std::time::Duration::from_millis(150)
        };
        assert!(rescan_asked(&mut h), "drawn: a frame when the rescan is due");
        h.app.frame.term_rects.clear();
        assert!(!rescan_asked(&mut h), "not drawn: no frames asked for");
    }

    /// The cell under a position doesn't depend on the scroll offset; the point's line does.
    #[test]
    fn point_in_cell_ignores_the_offset() {
        let mut h = crate::app::tests::TestApp::new(crate::config::Config::default(), crate::app::tests::DESKTOP);
        h.frames(5);
        let (id, rect) = *h.app.frame.term_rects.first().expect("no terminal shown");
        let m = h.app.pane_metrics(id);
        let size = h.app.panes.terminal(id).unwrap().size();
        let positions = [
            rect.min,
            rect.min + Vec2::new(m.width * 3.4, m.height * 2.6),
            rect.center(),
            rect.max - Vec2::splat(0.5),
            rect.min - Vec2::new(50.0, 40.0),
            rect.max + Vec2::new(300.0, 300.0),
            Pos2::new(rect.left() - 10.0, rect.center().y),
        ];
        for pos in positions {
            let (p0, _, col0, line0) = render::point_in(pos, rect, m, size, 0);
            let (p7, _, col7, line7) = render::point_in(pos, rect, m, size, 7);
            assert_eq!((col0, line0), (col7, line7), "at {pos:?}");
            assert_eq!(p0.line.0 - p7.line.0, 7, "at {pos:?}");
            assert_eq!(p0.column, p7.column, "at {pos:?}");
        }
    }

    /// Output arriving while the view is scrolled back moves the live offset (the view stays
    /// still) before the next draw: hit-testing must use the live offset, not the drawn one.
    #[test]
    fn point_at_follows_output_that_arrives_while_scrolled_back() {
        use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
        let mut h = crate::app::tests::TestApp::new(crate::config::Config::default(), crate::app::tests::DESKTOP);
        h.frames(5);
        let (id, rect) = *h.app.frame.term_rects.first().expect("no terminal shown");
        let lines = |from: usize, to: usize| (from..to).map(|n| format!("line {n}\r\n")).collect::<String>();
        {
            let t = h.app.panes.terminal(id).unwrap();
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            parser.advance(&mut *t.term.lock(), lines(0, 400).as_bytes());
        }
        h.app.panes.terminal_mut(id).unwrap().scroll(5);
        h.frames(3);
        let m = h.app.pane_metrics(id);
        let t = h.app.panes.terminal(id).unwrap();
        let drawn = t.drawn_display_offset().expect("no frame drawn");
        assert!(drawn > 0, "not scrolled back");
        // Output as the PTY thread delivers it, with no frame drawn after.
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut *t.term.lock(), lines(400, 410).as_bytes());
        let live = t.term.lock().grid().display_offset();
        assert_ne!(live, drawn, "the output didn't move the offset");
        assert_eq!(t.drawn_display_offset(), Some(drawn));
        let pos = rect.min + Vec2::new(m.width * 2.5, m.height * 3.5);
        let (point, ..) = render::point_at(pos, rect, m, t);
        assert_eq!(point.line.0, 3 - live as i32);
    }
}
