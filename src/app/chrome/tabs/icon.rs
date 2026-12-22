//! A tab's icon: the focused pane's app tile or a deck of them, redrawn while a tile moves.

use std::borrow::Cow;
use std::time::Duration;

use egui::{Rect, Vec2};

use crate::agents::model::{AgentKind, Status, tile_phase};
use crate::app::App;
use crate::pane::PaneId;
use crate::ui::{icons, motion::glide};

/// An app tile to draw: process, title mark, and animation phase (see [`icons::app_tile`]).
pub(super) type Tile<'a> = (&'a str, Option<&'a str>, Option<f32>);

/// How many times a second a moving tab tile is redrawn.
const TILE_FPS: f64 = 10.0;

/// Space between a tab's icon and its title.
const ICON_TITLE_GAP: f32 = 9.0;

/// `time` held to the start of its tile frame: a moving tile changes only [`TILE_FPS`] times a second.
fn tile_time(time: f64) -> f64 {
    (time * TILE_FPS).floor() / TILE_FPS
}

/// How long from `time` until the next tile frame.
fn until_next_tile_frame(time: f64) -> Duration {
    Duration::from_secs_f64((tile_time(time) + 1.0 / TILE_FPS - time).max(0.001))
}

/// The tile for a pane labelled `label` (its process and title mark) that shows a pipeline in
/// state `pipeline`, if it shows one: the pipeline's tile then (a pane attached to one runs
/// `ssh`), moving (at [`TILE_FPS`]; pass [`tile_time`]) while the pipeline runs and `animate` is on, at `time` seconds. Otherwise
/// its own, still.
fn tab_tile<'a>(label: (&'a str, Option<&'a str>), pipeline: Option<Status>, animate: bool, time: f64) -> Tile<'a> {
    match pipeline {
        Some(status) => (icons::PIPELINE_PROCESS, None, tile_phase(AgentKind::Pipeline, status, animate, time)),
        None => (label.0, label.1, None),
    }
}

impl App {
    /// The app tile pane `id` shows in its tab's icon deck: its process, title mark and
    /// animation phase (see [`Self::pane_tile`]).
    fn deck_card(&self, ctx: &egui::Context, id: PaneId) -> Tile<'_> {
        let (title, process) = self.pane_label(id);
        // Only a terminal's title is borrowed, and only a terminal's carries a mark (the
        // other kinds' processes never do, see `icons::title_mark`).
        let mark = match title {
            Cow::Borrowed(title) => icons::title_mark(process, title).0,
            Cow::Owned(_) => None,
        };
        self.pane_tile(ctx, id, (process, mark))
    }

    /// The tile for pane `id`, whose own label is `label` (process and title mark): a pane
    /// showing a pipeline gets the pipeline's tile, moving while it runs (see [`tab_tile`]).
    pub(super) fn pane_tile<'a>(&'a self, ctx: &egui::Context, id: PaneId, label: (&'a str, Option<&'a str>)) -> Tile<'a> {
        tab_tile(label, self.pane_pipeline(id), glide::animations(ctx), tile_time(ctx.input(|i| i.time)))
    }

    /// The tab's icon: the focused pane's app tile, or a deck with one card per pane (focused
    /// on top, up to 3 peeking out behind, each `step` further). With `center`, the whole deck
    /// is centered on `icon` rather than fanning out from it. `deck` is each pane and its
    /// card's depth (see [`Tab::deck_cards`]), `tile` the tab's own (see [`Self::pane_tile`]).
    /// A running pipeline's tile keeps the strip repainting while it moves, [`TILE_FPS`] times a second.
    /// Returns where the title text starts.
    ///
    /// [`Tab::deck_cards`]: crate::app::workspace::tabs::tab::Tab::deck_cards
    pub(super) fn tab_icon(&self, painter: &egui::Painter, deck: &[(PaneId, f32)], tile: Tile<'_>, icon: Rect, step: Vec2, center: bool) -> f32 {
        let ctx = painter.ctx();
        let mut text_left = icon.right() + ICON_TITLE_GAP;
        let moving = if deck.len() > 1 {
            let cards: Vec<(&str, Option<&str>, Option<f32>, f32)> = deck
                .iter()
                .map(|&(id, depth)| {
                    let (process, mark, phase) = self.deck_card(ctx, id);
                    (process, mark, phase, depth)
                })
                .collect();
            let behind = (cards.len() as f32 - 1.0).min(icons::STACK_DEPTH - 1.0);
            let icon = if center { icon.translate(-step * behind / 2.0) } else { icon };
            icons::icon_stack(painter, icon, &cards, step);
            text_left += step.x * behind;
            cards.iter().any(|c| c.2.is_some())
        } else {
            let (process, mark, phase) = tile;
            icons::app_tile(painter, icon, process, mark, phase);
            phase.is_some()
        };
        if moving {
            ctx.request_repaint_after(until_next_tile_frame(ctx.input(|i| i.time)));
        }
        text_left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_showing_a_pipeline_gets_its_tile_moving_while_it_runs() {
        // The pane runs ssh (attached to the pipeline's session); its tab shows the pipeline.
        let label = ("ssh", Some("✳"));
        let running = Status::Working;
        let (process, mark, phase) = tab_tile(label, Some(running), true, 0.4);
        assert_eq!((process, mark), (icons::PIPELINE_PROCESS, None));
        assert_eq!(phase, Some(icons::pipeline_phase(0.4)));
        // Still when animations are off, or once it stops running.
        assert_eq!(tab_tile(label, Some(running), false, 0.4), (icons::PIPELINE_PROCESS, None, None));
        assert_eq!(tab_tile(label, Some(Status::Idle), true, 0.4), (icons::PIPELINE_PROCESS, None, None));
        // Any other pane keeps its own tile, still.
        assert_eq!(tab_tile(label, None, true, 0.4), ("ssh", Some("✳"), None));
    }

    #[test]
    fn tile_frames_hold_ten_a_second() {
        assert!((tile_time(1.23) - 1.2).abs() < 1e-9);
        assert!((tile_time(1.2) - 1.2).abs() < 1e-9);
        let wait = until_next_tile_frame(1.23).as_secs_f64();
        assert!((wait - 0.07).abs() < 0.001, "{wait}");
        let phase = |t: f64| tab_tile(("ssh", None), Some(Status::Working), true, tile_time(t)).2;
        assert!(phase(1.21).is_some());
        assert_eq!(phase(1.21), phase(1.29));
        assert_ne!(phase(1.21), phase(1.31));
    }
}
