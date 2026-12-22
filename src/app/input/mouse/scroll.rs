//! Wheel scrolling and scrollback, and the redraw that held-back search results wait for.

use alacritty_terminal::term::TermMode;
use egui::{Modifiers, MouseWheelUnit, Pos2, Rect, Vec2};

use crate::pane::PaneId;
use crate::render;
use crate::terminal::input::{MouseAction, MouseButton};

use crate::app::App;
use crate::app::input::mouse::click::report_mouse;

/// Lines scrolled for each step of a wheel that counts in lines.
const LINES_PER_WHEEL_STEP: f32 = 3.0;

impl App {
    /// Wheel scrolling: reported to mouse-aware programs, turned into arrow keys on the
    /// alternate screen (less, man), otherwise scrolls the scrollback.
    pub(super) fn on_wheel(&mut self, pos: Pos2, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
        let Some((id, rect)) = self.terminal_at(pos) else { return };
        let m = self.pane_metrics(id);
        let Some(t) = self.panes.terminal(id) else { return };
        let lines_f = match unit {
            MouseWheelUnit::Point => delta.y / m.height,
            MouseWheelUnit::Line => delta.y * LINES_PER_WHEEL_STEP,
            MouseWheelUnit::Page => delta.y * t.size().lines as f32,
        };
        self.scroll_pane(id, rect, pos, lines_f, modifiers);
    }

    /// Scroll pane `id` by `lines_f` lines (positive shows older lines), as the wheel at
    /// `pos` would: reported to mouse-aware programs, turned into arrow keys on the
    /// alternate screen, otherwise through the scrollback. Returns false if the scrollback
    /// was already at its end (or the pane is gone).
    pub(super) fn scroll_pane(&mut self, id: PaneId, rect: Rect, pos: Pos2, lines_f: f32, modifiers: Modifiers) -> bool {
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
                report_mouse(t, MouseAction::Press, btn, (col, line), modifiers, mode);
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

    /// Search results held back while output streams: draw a frame when they're due. Read
    /// after drawing, whose search refresh is what holds them back, and only while the
    /// searched pane is drawn: that drawing is what searches again (a hidden or closed pane's
    /// results would otherwise ask for frames forever).
    pub(super) fn schedule_search_rescan(&self, ctx: &egui::Context) {
        if let Some(s) = &self.input.search
            && self.frame.term_rects.iter().any(|(id, _)| *id == s.pane)
            && let Some(due) = s.rescan_due()
        {
            ctx.request_repaint_after(due);
        }
    }
}
