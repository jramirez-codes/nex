//! Links under the pointer: the one Ctrl+hover underlines, and looking one up in a terminal.

use egui::{CursorIcon, Pos2, Rect};

use crate::pane::PaneId;
use crate::render;
use crate::terminal::search::{HoverKey, Link};

use crate::app::App;

impl App {
    /// Ctrl+hover (Cmd on macOS): find the link under the pointer (drawn underlined, opened
    /// by Ctrl/Cmd+click).
    pub(super) fn update_hover_link(&mut self, ctx: &egui::Context, hover: Option<Pos2>) {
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
    pub(super) fn link_at(&mut self, id: PaneId, rect: Rect, pos: Pos2) -> Option<Link> {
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
}

#[cfg(test)]
thread_local! {
    /// How many times [`App::link_at`] went past its cache (to the lock and the regex).
    pub(in crate::app) static LINK_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
