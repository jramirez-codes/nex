//! The clock the Agents pane's own animation runs on: working badges breathing and running
//! pipelines' tiles moving. It ticks in steps of [`STEP`] (12 a second, smooth for motion
//! this slow), so a frame drawn between two steps (the pointer moving, a row gliding) draws
//! the same phase, and the pane asks for the next frame only when the phase it draws would
//! change. It stands still, and asks for nothing, while the window isn't focused or nothing
//! breathes; and the ages ask for a frame only when one of their labels would read
//! differently.

use std::time::{Duration, Instant};

use crate::agents::model::elapsed_changes_in;
use crate::agents::view::rows::{Badge, Rows};

/// How long one step of the pulse lasts (seconds): 12 frames a second.
pub(in crate::agents::view) const STEP: f64 = 1.0 / 12.0;

/// `time` (seconds) snapped back to the start of its step.
pub(in crate::agents::view) fn step(time: f64) -> f64 {
    (time / STEP).floor() * STEP
}

/// How long from `time` until the next step starts (never zero, so a frame drawn right on a
/// step's start asks for the next one, not itself again).
pub(in crate::agents::view) fn until_next(time: f64) -> Duration {
    let next = step(time) + STEP;
    Duration::from_secs_f64((next - time).max(1e-3))
}

/// What to ask egui for to have the next frame at the next step's start, from `time`: egui
/// takes a frame's predicted time (`predicted_dt`) off every delay asked for, so that's added
/// back, or the frame would come early, draw the same phase, and ask again.
pub(in crate::agents::view) fn delay_to_next(time: f64, predicted_dt: f32) -> Duration {
    until_next(time) + Duration::try_from_secs_f32(predicted_dt).unwrap_or_default()
}

/// The pulse between frames: the time it was last drawn at.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::agents::view) struct Pulse {
    at: f64,
}

impl Pulse {
    /// The time to draw this frame's breathing badges and moving tiles at: `time`'s step while
    /// `live` (the window focused), else where it was last drawn, still.
    pub(in crate::agents::view) fn tick(&mut self, time: f64, live: bool) -> f64 {
        if live {
            self.at = step(time);
        }
        self.at
    }
}

/// How long from `now` until some row's age label (see [`crate::agents::model::elapsed`])
/// reads differently; `None` when no row shows an age (a queued one says `Queued`).
pub(in crate::agents::view) fn next_age_change(rows: &Rows, now: Instant) -> Option<Duration> {
    rows.rows.iter().filter(|r| r.badge != Badge::Queued).map(|r| elapsed_changes_in(now.saturating_duration_since(r.agent.since))).min()
}
