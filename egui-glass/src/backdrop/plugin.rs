//! The egui plugin that hands each frame's output to the [`Tracker`].

use std::sync::{Arc, Mutex};

use egui::{Context, FullOutput};

use crate::backdrop::Tracker;

/// Feeds each frame's output to its [`Tracker`]; [`crate::install`] adds it to the context.
pub(crate) struct Plugin {
    pub(crate) tracker: Arc<Mutex<Tracker>>,
    /// Whether glass was on as the pass ended: off, the output isn't looked at.
    enabled: bool,
    /// Whether an output went unread while glass was off.
    skipped: bool,
}

impl Plugin {
    pub(crate) fn new(tracker: Arc<Mutex<Tracker>>) -> Self {
        Self { tracker, enabled: false, skipped: false }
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
            // Texture updates in this output go unseen: pixels may change behind the shapes.
            self.skipped = true;
            return;
        }
        let textures_changed = !output.textures_delta.is_empty();
        let skipped = std::mem::take(&mut self.skipped);
        if let Ok(mut t) = self.tracker.lock() {
            if skipped {
                t.invalidate();
            }
            t.set_output(&output.shapes, textures_changed);
        }
    }
}
