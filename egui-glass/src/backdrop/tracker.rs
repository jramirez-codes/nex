//! The latest frame's shapes as the [`Tracker`] holds them, and the snapshots taken from them.

use std::collections::HashMap;

use egui::Rect;
use egui::epaint::{ClippedShape, TessellationOptions};

use crate::backdrop::Snapshot;
use crate::backdrop::frame::{Item, Kind, flatten, has_glass};
use crate::backdrop::snapshot::SnapItem;

/// The latest frame's shapes and the glass among them, shared by the [`Plugin`](crate::backdrop::Plugin) that fills it
/// and the renderer that reads it.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    epoch: u64,
    frame: u64,
    /// Whether glass painted since the last output.
    drawn: bool,
    last_pass: Option<(f32, TessellationOptions)>,
    /// The latest output's shapes in paint order, up to its last glass.
    pub(super) items: Vec<Item>,
    /// Glass serial → its index in `items`.
    pub(super) glass: HashMap<u64, usize>,
    /// Glass serial → the version it drew from this frame.
    painted: HashMap<u64, u64>,
}

impl Tracker {
    /// Called as each pass ends: a change of `ppp` or `tess` since the last call bumps the
    /// epoch (the same shapes then draw other pixels).
    pub(crate) fn note_pass(&mut self, ppp: f32, tess: &TessellationOptions) {
        if let Some((last_ppp, last_tess)) = &self.last_pass
            && (*last_ppp != ppp || last_tess != tess)
        {
            self.epoch += 1;
        }
        self.last_pass = Some((ppp, *tess));
    }

    /// Replaces the frame with the output's `shapes` (paint order). The frame count advances
    /// only if glass painted ([`Tracker::painted`]) since the previous output: a pass egui
    /// discards and repeats paints nothing and isn't a frame.
    /// `textures_changed` (the output updates or frees a texture) bumps the epoch.
    pub(crate) fn set_output(&mut self, shapes: &[ClippedShape], textures_changed: bool) {
        if std::mem::take(&mut self.drawn) {
            self.frame += 1;
        }
        self.painted.clear();
        if textures_changed {
            self.epoch += 1;
        }
        self.items.clear();
        self.glass.clear();
        // Most outputs have no glass: look before cloning anything.
        if !shapes.iter().any(|s| has_glass(&s.shape)) {
            return;
        }
        for ClippedShape { clip_rect, shape } in shapes {
            flatten(shape, *clip_rect, &mut self.items, &mut self.glass);
        }
        // What is painted after the last glass is never read.
        let keep = self.glass.values().max().map_or(0, |&last| last + 1);
        self.items.truncate(keep);
    }

    /// Makes every snapshot taken before unequal to every one taken after.
    pub(crate) fn invalidate(&mut self) {
        self.epoch += 1;
    }

    /// How many painted frames: an output advances it only if glass painted since the one before.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// What was painted before glass `serial` (its [`crate::restyle`](mod@crate::restyle) call's serial) in the
    /// latest frame, where it touches `area` (points). `None` when that glass isn't in the
    /// latest frame, or something there can't be compared.
    pub(crate) fn snapshot(&self, serial: u64, area: Rect) -> Option<Snapshot> {
        let &end = self.glass.get(&serial)?;
        let mut items = Vec::new();
        for item in &self.items[..end] {
            if item.area.is_negative() || !item.area.intersects(area) {
                continue;
            }
            match &item.kind {
                Kind::Opaque => return None,
                Kind::Shape { clip, shape } => items.push(SnapItem::Shape { clip: *clip, shape: shape.clone() }),
                Kind::Glass { serial, clip, rect, radius, mat } => {
                    let version = self.painted.get(serial).copied().unwrap_or(0);
                    items.push(SnapItem::Glass { clip: *clip, rect: *rect, radius: *radius, mat: *mat, version });
                }
            }
        }
        Some(Snapshot { epoch: self.epoch, items })
    }

    /// Notes that glass `serial` drew, this frame, from the capture of version `version`
    /// (unique per capture; a glass that captured for itself alone gets a fresh one).
    pub(crate) fn painted(&mut self, serial: u64, version: u64) {
        self.drawn = true;
        self.painted.insert(serial, version);
    }
}
