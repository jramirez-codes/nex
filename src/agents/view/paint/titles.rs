//! The top rows whose title runs on into line 2 ([`paint::long_titles`]), kept between frames:
//! worked out again only when the rows, the width or what's on screen changes, or when an age
//! label it measured would read differently.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use egui::Painter;

use crate::agents::model::{AgentKey, Viewing, elapsed_changes_in};
use crate::agents::view::paint;
use crate::agents::view::rows::Rows;

/// The long titles as last worked out, and what they were worked out from.
#[derive(Default)]
pub(in crate::agents::view) struct Titles {
    /// How many times they were worked out (not taken from the cache), for tests.
    pub(in crate::agents::view) made: u64,
    /// The rows' generation, the width and the viewing they were worked out for.
    from: Option<(u64, f32, Viewing)>,
    /// When an age label they measured next reads differently; `None`: never.
    until: Option<Instant>,
    /// The answer.
    long: HashSet<AgentKey>,
}

impl Titles {
    /// [`paint::long_titles`] of `rows` at `width` with `viewing` on screen, as of `now`.
    pub(in crate::agents::view) fn long(&mut self, p: &Painter, rows: &Arc<Rows>, width: f32, viewing: &Viewing, now: Instant) -> HashSet<AgentKey> {
        let same = self.from.as_ref().is_some_and(|(g, w, v)| *g == rows.generation && *w == width && v == viewing);
        if same && self.until.is_none_or(|u| now < u) {
            return self.long.clone();
        }
        self.made += 1;
        self.long = paint::long_titles(p, rows, width, viewing, now);
        self.until = rows
            .rows
            .iter()
            .filter(|r| paint::may_run_on(r))
            .map(|r| elapsed_changes_in(now.saturating_duration_since(r.agent.since)))
            .min()
            .map(|d| now + d);
        self.from = Some((rows.generation, width, viewing.clone()));
        self.long.clone()
    }
}
