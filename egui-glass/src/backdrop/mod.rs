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
//! Only painted frames count ([`Tracker::frame`]): a pass egui discards and repeats paints no
//! glass. Turning glass back on after outputs went unread invalidates, since their texture
//! updates were never seen.
//!
//! Glass painted earlier in the area counts by the version of the capture it drew from
//! ([`Tracker::painted`]), so a change behind it reaches the glass in front too.
//!
//! This assumes the shapes egui hands out are the ones painted: nothing may change
//! `FullOutput::shapes` after the output hook (eframe doesn't).
//!
//! Files (start with [`Tracker`] in `tracker.rs`):
//! - `plugin.rs`: the egui plugin that hands each output to the tracker.
//! - `tracker.rs`: the latest frame and the snapshots taken from it.
//! - `frame.rs`: flattening an output's shapes into the items a snapshot is made of.
//! - `snapshot.rs`: what a snapshot keeps and when two are equal.
//! - `tests.rs`: tests of the tracker, its snapshots and the plugin.

mod frame;
mod plugin;
mod snapshot;
#[cfg(test)]
mod tests;
mod tracker;

pub(crate) use plugin::Plugin;
pub(crate) use snapshot::Snapshot;
pub(crate) use tracker::Tracker;
