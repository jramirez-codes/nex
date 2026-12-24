//! How each liquid blob badge moves (see `paint::badge`): its place in its motion and how
//! lively it is, kept between frames, so an agent starting or stopping under it speeds it up
//! or calms it down without a jump. They move by the steps of the `pulse`, so they stand
//! still while it does.

use std::collections::HashMap;

use crate::agents::model::AgentKey;
use crate::agents::view::rows::Rows;

/// The count of agents at work beyond which a blob gets no livelier.
const MOST: usize = 8;
/// With more agents at work than this, the blob's fast ripple joins in.
const RIPPLE_PAST: usize = 3;
/// How long the liveliness takes to go most of the way to a new count's (seconds).
const EASE: f64 = 0.6;
/// The longest a blob moves on in one go (seconds): after a longer pause (the window
/// unfocused, the pane hidden) it goes on from where it was.
const LONGEST: f64 = 0.25;

/// One blob's motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::agents::view) struct Liquid {
    /// How many agents are at work under it: what `lively` and `ripple` head for.
    active: usize,
    /// How far its waves have run (seconds at the calmest speed).
    pub(in crate::agents::view) turned: f64,
    /// 0 (one agent at work, or none yet) to 1 ([`MOST`] or more).
    pub(in crate::agents::view) lively: f64,
    /// How much of the fast ripple shows, 0 to 1.
    pub(in crate::agents::view) ripple: f64,
}

impl Liquid {
    /// A blob starting out as lively as `active` agents at work make it.
    pub(in crate::agents::view) fn new(active: usize) -> Liquid {
        let (lively, ripple) = Liquid::heading(active);
        Liquid { active, turned: 0.0, lively, ripple }
    }

    /// The `lively` and `ripple` of `active` agents at work.
    fn heading(active: usize) -> (f64, f64) {
        let lively = (active.clamp(1, MOST) - 1) as f64 / (MOST - 1) as f64;
        (lively, if active > RIPPLE_PAST { 1.0 } else { 0.0 })
    }

    /// `dt` seconds on: closer to its count's liveliness, and moved at one to two times the
    /// calmest speed by how lively it is.
    fn advance(&mut self, dt: f64) {
        let (lively, ripple) = Liquid::heading(self.active);
        let part = 1.0 - (-dt / EASE).exp();
        self.lively += (lively - self.lively) * part;
        self.ripple += (ripple - self.ripple) * part;
        self.turned += dt * (1.0 + self.lively);
    }
}

/// Every blob's motion, by its agent's key.
#[derive(Default)]
pub(in crate::agents::view) struct Blobs {
    /// The pulse they were last moved to.
    at: Option<f64>,
    by: HashMap<AgentKey, Liquid>,
}

impl Blobs {
    /// Move the blobs of `rows` on to `pulse` (not while `animate` is off), a new one starting
    /// at its count's liveliness. One whose row is gone is kept while the row is `drawn`,
    /// fading out, then dropped; one whose row has no blob any more is dropped.
    pub(in crate::agents::view) fn update(&mut self, rows: &Rows, pulse: f64, animate: bool, drawn: impl Fn(AgentKey) -> bool) {
        let dt = self.at.replace(pulse).map_or(0.0, |was| (pulse - was).clamp(0.0, LONGEST));
        self.by.retain(|key, _| rows.index.get(key).map_or_else(|| drawn(*key), |&i| rows.rows[i].blob.is_some()));
        for (key, active) in rows.rows.iter().filter_map(|r| Some((r.key(), r.blob?))) {
            self.by.entry(key).or_insert_with(|| Liquid::new(active)).active = active;
        }
        if animate && dt > 0.0 {
            self.by.values_mut().for_each(|b| b.advance(dt));
        }
    }

    /// The motion of the blob of the agent with key `key`, if it has one.
    pub(in crate::agents::view) fn get(&self, key: AgentKey) -> Option<Liquid> {
        self.by.get(&key).copied()
    }
}
