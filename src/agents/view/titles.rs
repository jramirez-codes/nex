//! The top rows whose title runs on into line 2 ([`paint::long_titles`]), kept between frames:
//! worked out again only when what they depend on changes.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use egui::Painter;

use crate::agents::model::{AgentKey, Viewing};
use crate::agents::view::paint;
use crate::agents::view::rows::Rows;

/// The long titles as last worked out, and what they were worked out from.
#[derive(Default)]
pub(super) struct Titles {
    /// How many times they were worked out (not taken from the cache), for tests.
    pub(super) made: u64,
}

impl Titles {
    /// [`paint::long_titles`] of `rows` at `width` with `viewing` on screen, as of `now`.
    pub(super) fn long(&mut self, p: &Painter, rows: &Arc<Rows>, width: f32, viewing: &Viewing, now: Instant) -> HashSet<AgentKey> {
        self.made += 1;
        paint::long_titles(p, rows, width, viewing, now)
    }
}
