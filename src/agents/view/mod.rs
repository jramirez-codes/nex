//! Drawing the Agents pane, in the style of a macOS / iOS sidebar: one continuous list,
//! Mail-style rows under small grey section headers. Pipelines come first (every pipeline
//! run, whoever started it; a run never moves between sections), then the standalone
//! agents in Needs you, Working, Idle and Done; an empty section is left out.
//!
//! Every row has one shape: an avatar (the agent kind's icon, round; a pipeline's tile a
//! rounded square) with the status as a small badge on its corner; its name with its age
//! right-aligned; its task (orange when it needs you); its kind, folder or worktree, and tab.
//! A pipeline's row says where it came from (`from <agent>`) and has a segmented step bar;
//! an agent's has a link under it per pipeline it started, which moves the selection to that
//! pipeline's row and flashes it. A team's members hang off its top row by tree connectors
//! (`layout::branch_slots`), in compact rows; Space or the chevron opens and closes a team.
//! Narrow (a phone), the sections are iOS inset groups.
//!
//! The work divides by role: `rows` (what each row shows, worked out once per change of
//! the list), `text` (the words), `layout` (where everything goes), `paint` (the leaf
//! painters), `viewing` (what's on screen), `reveal` (a press and hold scrolling cut-off
//! lines), and here the state kept between frames ([`ViewState`]), what a frame shares
//! (`Frame`), and the orchestration: `paint`, scrolling, clicks and motion. Tests are in
//! `tests`, a file for each of these.

mod layout;
mod paint;
mod reveal;
mod rows;
#[cfg(test)]
mod tests;
mod text;
mod viewing;

pub use rows::Badge;

use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, FontId, Painter, Rect, Ui, Vec2};

use crate::agents::AgentsPane;
use crate::agents::model::{Agents, Viewing};
use crate::agents::view::paint::{empty_state, host_notes};
use crate::agents::view::rows::Rows;
use crate::ui::glide::animations;
use crate::ui::notice::{Notice, Notices};
use crate::ui::theme::Theme;
use crate::ui::widgets::PaneFrame;

/// The host notices' inset from the body's edges.
const SIDE: f32 = 18.0;

/// What the view keeps between frames.
pub(super) struct ViewState {
    /// Scroll so the highlighted row is in view on the next frame (after a key moved it).
    pub reveal_selection: bool,
    /// A row jumped to its agent since a key last moved the highlight: the highlight isn't
    /// drawn, so coming back from that agent's tab no row is highlighted for it. It's still
    /// where Enter goes.
    pub(super) jumped: bool,
    /// The rows, made again only when the list's generation changes.
    rows: Option<Arc<Rows>>,
    /// The host notices above the list, kept while they fade out.
    notices: Notices,
}

impl ViewState {
    pub(super) fn new() -> ViewState {
        ViewState { reveal_selection: false, jumped: false, rows: None, notices: Notices::default() }
    }

    /// `agents` as rows: the ones made last time, unless the list changed since. Says
    /// whether they were made again.
    fn rows(&mut self, agents: &Agents) -> (Arc<Rows>, bool) {
        if let Some(rows) = self.rows.as_ref().filter(|r| r.generation == agents.generation()) {
            return (Arc::clone(rows), false);
        }
        let rows = Arc::new(Rows::new(agents));
        self.rows = Some(Arc::clone(&rows));
        (rows, true)
    }
}

/// What [`AgentsPane::paint`] draws, besides where.
pub struct PaintArgs<'a> {
    /// The pane's id, for its widgets' ids.
    pub pane: u64,
    pub focused: bool,
    pub c: &'a Theme,
    /// All the agents, sorted.
    pub agents: &'a Agents,
    /// One notice per ssh host that can't be watched, shown above the list.
    pub notes: &'a [Notice],
    /// The terminal tab on screen (`None` for the Agents / Files tab).
    pub shown_tab: Option<usize>,
    /// Which agents are on screen: their `Tab N` is in the accent color.
    pub viewing: &'a Viewing,
}

/// Everything a frame's drawing shares.
struct Frame<'a> {
    /// What every pane's frame has; `clip` is the pane's visible content.
    base: PaneFrame<'a>,
    /// Which agents are on screen, for their rows' `Tab N`.
    viewing: &'a Viewing,
    now: Instant,
    /// Seconds, for the breathing badges.
    time: f64,
    animate: bool,
}

impl<'a> std::ops::Deref for Frame<'a> {
    type Target = PaneFrame<'a>;

    fn deref(&self) -> &PaneFrame<'a> {
        &self.base
    }
}

fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

impl AgentsPane {
    /// Draw the pane into `rect` (below the pane header, edge to edge of the card), showing
    /// what `args` says (see [`PaintArgs`]).
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: PaintArgs) {
        let PaintArgs { pane, focused, c, agents, notes, shown_tab: _, viewing } = args;
        let ctx = ui.ctx().clone();
        let f = Frame {
            base: PaneFrame { ui, theme: c, pane, clip: rect.intersect(painter.clip_rect()), focused },
            viewing,
            now: Instant::now(),
            time: ctx.input(|i| i.time),
            animate: animations(&ctx),
        };
        let painter = &painter.with_clip_rect(f.clip);
        let mut body = Rect::from_min_max(rect.min + Vec2::new(0.0, 6.0), rect.max);
        let notices = self.view.notices.update(f.time, notes, f.animate);
        if !notices.is_empty() {
            body.min.y += host_notes(&f, painter, body, &notices);
        }
        if !body.is_positive() {
            return;
        }
        let (rows, _) = self.view.rows(agents);
        if rows.rows.is_empty() {
            empty_state(&f, painter, body);
        }
    }

    /// The header's counts after the pane's title, each in its color: `2 need you`,
    /// `7 working`, `1 in review` (non-zero ones only), as of the last frame drawn.
    pub fn header_counts(&self) -> Vec<(Color32, &str)> {
        self.view.rows.as_ref().map_or_else(Vec::new, |r| r.counts.iter().map(|(b, t)| (paint::badge_color(*b), t.as_str())).collect())
    }
}
