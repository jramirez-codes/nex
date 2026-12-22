//! The top rows whose title runs on into line 2 ([`long_titles`]), kept between frames:
//! worked out again only when the rows, the width or what's on screen changes, or when an age
//! label it measured would read differently.

use crate::agents::view::paint::{row::NAME_ROOM_MIN, row::PILL_H, row::PILL_ICON, row::pill_word};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, Painter};

use crate::agents::model::{AgentKey, Viewing, elapsed, elapsed_changes_in};
use crate::agents::view::layout::Metrics;
use crate::agents::view::rows::{Row, RowKind, Rows};
use crate::agents::view::ui_font;
use crate::ui::paint;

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
    /// [`long_titles`] of `rows` at `width` with `viewing` on screen, as of `now`.
    pub(in crate::agents::view) fn long(&mut self, p: &Painter, rows: &Arc<Rows>, width: f32, viewing: &Viewing, now: Instant) -> HashSet<AgentKey> {
        let same = self.from.as_ref().is_some_and(|(g, w, v)| *g == rows.generation && *w == width && v == viewing);
        if same && self.until.is_none_or(|u| now < u) {
            return self.long.clone();
        }
        self.made += 1;
        self.long = long_titles(p, rows, width, viewing, now);
        self.until = rows
            .rows
            .iter()
            .filter(|r| may_run_on(r))
            .map(|r| elapsed_changes_in(now.saturating_duration_since(r.agent.since)))
            .min()
            .map(|d| now + d);
        self.from = Some((rows.generation, width, viewing.clone()));
        self.long.clone()
    }
}

/// Whether `row`'s title may run on into line 2: a top agent row with no task. Its age label
/// is what [`long_titles`] measures, so what caches it needs the same rows.
pub(in crate::agents::view) fn may_run_on(r: &Row) -> bool {
    r.kind == RowKind::Agent && r.task.is_none()
}

/// The top agent rows of `rows` with nothing for line 2 whose title is too long for line 1
/// at `width` (so it runs on into line 2 and the row is that much taller): its line 1 as
/// [`row`] lays it out, beside its age, its chevron if it's a team's and its Viewing pill if
/// it's on screen.
pub(in crate::agents::view) fn long_titles(p: &Painter, rows: &Rows, width: f32, viewing: &Viewing, now: Instant) -> HashSet<AgentKey> {
    let m = Metrics::for_width(width);
    let text_x = m.side + m.pad + m.avatar + m.gap;
    rows.rows
        .iter()
        .filter(|r| may_run_on(r))
        .filter(|r| {
            let mut right = width - m.side - m.pad;
            if rows.teams[r.team].opens() {
                right -= 22.0;
            }
            let age = p.layout_no_wrap(elapsed(now.saturating_duration_since(r.agent.since)), ui_font(m.font3), Color32::WHITE);
            let mut name_end = right - age.size().x - 8.0;
            if viewing.of(&r.agent).is_some() {
                let word = p.layout_no_wrap(pill_word(viewing.pinned(&r.agent)).into(), paint::bold(11.0), Color32::WHITE);
                let full = 8.0 + PILL_ICON + 5.0 + word.size().x + 9.0;
                let w = if name_end - full - 8.0 - text_x < NAME_ROOM_MIN { PILL_H + 4.0 } else { full };
                name_end -= w + 8.0;
            }
            p.layout_no_wrap(r.name.clone(), paint::bold(m.font1), Color32::WHITE).size().x > name_end - text_x
        })
        .map(Row::key)
        .collect()
}
