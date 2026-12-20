//! What each glass's backdrop held, frame to frame, so the renderer can keep a blurred
//! capture while nothing behind the glass has changed.
//!
//! A glass callback captures the framebuffer where it reads. Those pixels are exactly what the
//! shapes painted before it there drew: egui paints the frame's shapes in order over the
//! clear color. So [`Plugin`] keeps the shapes of each frame's output ([`Tracker::set_output`],
//! from egui's output hook, after layers are ordered and transformed), and at paint time
//! [`Tracker::snapshot`] lists the ones before a glass that touch the area it reads. Two
//! equal snapshots mean the same pixels, so the renderer reuses the capture it blurred then.
//!
//! What a snapshot can't see, it refuses to vouch for: a paint callback that isn't glass or a
//! shape drawn with a user (native) texture makes the snapshot `None`, and the glass captures
//! as it always did. Anything that changes pixels without changing shapes bumps the epoch every
//! snapshot carries: texture updates in the output, a new pixels-per-point or tessellation
//! options, and [`crate::invalidate`] for what only the host knows (its clear color).
//!
//! Glass painted earlier in the area counts by the version of the capture it drew from
//! ([`Tracker::painted`]), so a change behind it reaches the glass in front too.
//!
//! This assumes the shapes egui hands out are the ones painted: nothing may change
//! `FullOutput::shapes` after the output hook (eframe doesn't).

use std::sync::{Arc, Mutex};

use egui::epaint::{ClippedShape, TessellationOptions};
use egui::{Context, FullOutput, Rect};

/// What was painted before one glass where it reads, as of one frame. Compare two with `==`.
#[allow(dead_code)] // TEMP: until the renderer reads it (part B removes this).
#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    epoch: u64,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        let _ = (self.epoch, other.epoch);
        false
    }
}

/// The latest frame's shapes and the glass among them, shared by the [`Plugin`] that fills it
/// and the renderer that reads it.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    epoch: u64,
    frame: u64,
}

#[allow(dead_code)] // TEMP: until the renderer reads it (part B removes this).
impl Tracker {
    /// Called as each pass ends: a change of `ppp` or `tess` since the last call bumps the
    /// epoch (the same shapes then draw other pixels).
    pub(crate) fn note_pass(&mut self, ppp: f32, tess: &TessellationOptions) {
        let _ = (ppp, tess);
    }

    /// Replaces the frame with the output's `shapes` (paint order) and counts a new frame.
    /// `textures_changed` (the output updates or frees a texture) bumps the epoch.
    pub(crate) fn set_output(&mut self, shapes: &[ClippedShape], textures_changed: bool) {
        let _ = (shapes, textures_changed);
        self.frame += 1;
    }

    /// Makes every snapshot taken before unequal to every one taken after.
    pub(crate) fn invalidate(&mut self) {
        self.epoch += 1;
    }

    /// How many outputs [`Tracker::set_output`] has seen.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// What was painted before glass `serial` (its [`crate::restyle`] call's serial) in the
    /// latest frame, where it touches `area` (points). `None` when that glass isn't in the
    /// latest frame, or something there can't be compared.
    pub(crate) fn snapshot(&self, serial: u64, area: Rect) -> Option<Snapshot> {
        let _ = (serial, area, self.epoch);
        None
    }

    /// Notes that glass `serial` drew, this frame, from the capture of version `version`
    /// (unique per capture; a glass that captured for itself alone gets a fresh one).
    pub(crate) fn painted(&mut self, serial: u64, version: u64) {
        let _ = (serial, version);
    }
}

/// Feeds each frame's output to its [`Tracker`]; [`crate::install`] adds it to the context.
pub(crate) struct Plugin {
    pub(crate) tracker: Arc<Mutex<Tracker>>,
    /// Whether glass was on as the pass ended: off, the output isn't looked at.
    enabled: bool,
}

impl Plugin {
    pub(crate) fn new(tracker: Arc<Mutex<Tracker>>) -> Self {
        Self { tracker, enabled: false }
    }

    /// The tracker of the plugin `ctx` has, adding one if it has none.
    pub(crate) fn tracker(ctx: &Context) -> Arc<Mutex<Tracker>> {
        if let Some(tracker) = ctx.with_plugin(|p: &mut Self| p.tracker.clone()) {
            return tracker;
        }
        let tracker = Arc::new(Mutex::new(Tracker::default()));
        ctx.add_plugin(Self::new(tracker.clone()));
        tracker
    }
}

impl egui::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "egui_glass::backdrop"
    }

    fn on_end_pass(&mut self, ctx: &Context) {
        self.enabled = crate::is_enabled(ctx);
        let ppp = ctx.pixels_per_point();
        let tess = ctx.tessellation_options(|o| *o);
        if let Ok(mut t) = self.tracker.lock() {
            t.note_pass(ppp, &tess);
        }
    }

    fn output_hook(&mut self, output: &mut FullOutput) {
        if !self.enabled {
            return;
        }
        let textures_changed = !output.textures_delta.is_empty();
        if let Ok(mut t) = self.tracker.lock() {
            t.set_output(&output.shapes, textures_changed);
        }
    }
}
