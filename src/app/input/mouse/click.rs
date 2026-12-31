//! A mouse button pressed, dragged, released: selecting text, and reporting to the programs
//! that take the mouse.

use std::time::{Duration, Instant};

use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{Modifiers, PointerButton, Pos2, Rect, Vec2};

use crate::pane::PaneId;
use crate::render;
use crate::terminal::Terminal;
use crate::terminal::input::{self, MouseAction, MouseButton};
use crate::ui::overlays::edit_menu::MenuStyle;

use crate::app::App;
use crate::app::actions::Action;
use crate::app::input::mouse::MouseState;
use crate::app::input::mouse::touch::{TouchGesture, TouchPress};

/// Clicks closer together than this (in time and distance) count as a double/triple click.
const MULTI_CLICK_TIME: Duration = Duration::from_millis(400);
const MULTI_CLICK_DISTANCE: f32 = 6.0;
/// How far a held click must move to be a drag: a click that slips over a cell's edge is
/// still the program's.
const DRAG_SLOP: f32 = 4.0;

/// A press in an agent's pane, which nex selects with though the program takes the mouse:
/// what to click with, should nothing be selected by the time it is let go.
pub(super) struct HeldClick {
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

impl MouseState {
    /// Count a press at `pos` towards a double (word) or triple (line) click, and remember it.
    fn count_click(&mut self, pos: Pos2) -> u8 {
        let now = Instant::now();
        let count = match self.last_click {
            Some((at, p, n)) if now - at < MULTI_CLICK_TIME && p.distance(pos) < MULTI_CLICK_DISTANCE => n % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, pos, count));
        self.click_count = count;
        count
    }
}

/// Tell the program in `t` about a mouse event at `cell` (column, line), if `mode` asks for it.
pub(super) fn report_mouse(t: &mut Terminal, action: MouseAction, button: MouseButton, cell: (usize, usize), modifiers: Modifiers, mode: TermMode) {
    if let Some(b) = input::encode_mouse(action, button, cell.0, cell.1, modifiers, mode) {
        t.write(b);
    }
}

/// A whole left click at `cell`: press, then release.
pub(super) fn report_click(t: &mut Terminal, cell: (usize, usize), modifiers: Modifiers, mode: TermMode) {
    for action in [MouseAction::Press, MouseAction::Release] {
        report_mouse(t, action, MouseButton::Left, cell, modifiers, mode);
    }
}

/// A press held back from an agent is clicked now, if the program still takes the mouse.
fn replay_click(t: &mut Terminal, held_click: Option<HeldClick>) {
    let mode = *t.term.lock().mode();
    if let Some(HeldClick { cell, modifiers, .. }) = held_click
        && mode.intersects(TermMode::MOUSE_MODE)
    {
        report_click(t, cell, modifiers, mode);
    }
}

impl App {
    /// A button press: open a Ctrl+clicked (Cmd+clicked on macOS) link, report it to the program, or start a selection.
    /// In an agent's pane, a left press starts a selection (and a right press on one opens the
    /// menu) though the program takes the mouse.
    pub(super) fn on_press(&mut self, ctx: &egui::Context, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        if !self.settle_press(ctx, pos) {
            return;
        }
        let Some((id, rect)) = self.terminal_at(pos) else { return };
        // A finger decides what it is doing once it moves, is held, or lifts.
        if button == PointerButton::Primary && ctx.input(|i| i.any_touches()) {
            self.start_touch_press(ctx, id, rect, pos);
            return;
        }
        self.close_edit_menu(false);
        if self.open_hovered_link(id, button, modifiers) {
            return;
        }
        self.pending.push(Action::FocusPane(id));
        self.press_terminal(id, rect, pos, button, modifiers);
    }

    /// What any press does before it reaches a terminal: stop a fling, close a note's menu,
    /// note the note a finger is on. False if the press is for something floating on top.
    fn settle_press(&mut self, ctx: &egui::Context, pos: Pos2) -> bool {
        self.input.mouse.note_finger = None;
        // Any press stops a fling, as a finger on a scrolling list does.
        self.input.mouse.fling = None;
        // The keyboard button floats over the terminal, and so does the edit menu: their
        // taps are their own.
        if self.chrome.keyboard_button.rect.is_some_and(|r| r.contains(pos)) || self.edit_menu_rect().is_some_and(|r| r.contains(pos)) {
            return false;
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
        true
    }

    /// A finger down on terminal `id`: focus it and watch what the finger does.
    fn start_touch_press(&mut self, ctx: &egui::Context, id: PaneId, rect: Rect, pos: Pos2) {
        self.pending.push(Action::FocusPane(id));
        let at = ctx.input(|i| i.time);
        self.input.mouse.touch = Some(TouchPress { id, rect, origin: pos, last: pos, at, velocity: Vec2::ZERO, gesture: TouchGesture::Pending });
    }

    /// Open the hovered link if this is a Ctrl+click (Cmd+click) on it. True if it was.
    fn open_hovered_link(&mut self, id: PaneId, button: PointerButton, modifiers: Modifiers) -> bool {
        if modifiers.command
            && button == PointerButton::Primary
            && let Some((link_pane, link)) = &self.input.hover_link
            && *link_pane == id
        {
            (self.input.open_link)(link.uri.as_ref());
            return true;
        }
        false
    }

    /// A mouse button down on terminal `id`: it goes to the program, or starts a selection.
    fn press_terminal(&mut self, id: PaneId, rect: Rect, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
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
                report_mouse(t, MouseAction::Press, btn, (col, line), modifiers, mode);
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

        let count = self.input.mouse.count_click(pos);
        t.term.lock().selection = Some(Selection::new(selection_type(count, modifiers.alt), point, side));
    }

    /// Pointer motion: extend the selection or report a drag while a button is held, or report
    /// plain motion to programs that asked for it.
    pub(super) fn on_move(&mut self, ctx: &egui::Context, pos: Pos2) {
        if self.input.mouse.touch.as_ref().is_some_and(|p| p.gesture != TouchGesture::Selecting) {
            self.on_touch_move(ctx, pos);
            return;
        }
        if let Some((id, held)) = self.input.mouse.capture {
            let rect = self.rect_now(id, held);
            self.input.mouse.capture = Some((id, rect));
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
            report_mouse(t, MouseAction::Motion(None), MouseButton::Left, (col, line), mods, mode);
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
                report_mouse(t, MouseAction::Motion(Some(btn)), btn, (col, line), mods, mode);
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
    pub(super) fn on_release(&mut self, ctx: &egui::Context, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.close_tapped_note_menu(ctx);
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
            report_mouse(t, MouseAction::Release, btn, (col, line), modifiers, mode);
        } else if button == PointerButton::Primary {
            mouse_menu = self.finish_selection(ctx, id, rect, pos, held_click);
        }
        // A long press ends: offer the edit menu over what it selected (a mouse's selection
        // gets the smaller one).
        if touch.is_some() {
            self.open_edit_menu(id, MenuStyle::Touch);
        } else if mouse_menu {
            self.open_edit_menu(id, MenuStyle::Mouse);
        }
    }

    /// A finger tapping a note closes its menu (hidden while the finger was down, it can't
    /// see the tap itself once faded); a menu this release opened stays.
    fn close_tapped_note_menu(&mut self, ctx: &egui::Context) {
        if let Some(pane) = self.input.mouse.note_finger.take()
            && ctx.input(|i| i.pointer.any_click())
            && self.input.edit_menu.as_ref().is_some_and(|m| m.pane == pane && !m.fresh)
        {
            self.close_edit_menu(false);
        }
    }

    /// The left button let go while selecting in terminal `id`: keep (and maybe copy) the
    /// selection, or take it for a click. True if the mouse's edit menu should open.
    fn finish_selection(&mut self, ctx: &egui::Context, id: PaneId, rect: Rect, pos: Pos2, held_click: Option<HeldClick>) -> bool {
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal_mut(id) else { return false };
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
            replay_click(t, held_click);
            return false;
        }
        // A drag, or a double or triple click, left a selection. One of an agent's blank
        // cells is dropped: it would only hold back the hover reports.
        if held_click.is_some() && text.is_none() {
            t.term.lock().selection = None;
        }
        let mouse_menu = text.is_some();
        if self.cfg.copy_on_select
            && let Some(text) = text
        {
            self.clipboard_toast(ctx, "Copied", &text);
            ctx.copy_text(text);
        }
        mouse_menu
    }
}
