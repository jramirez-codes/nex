//! The motion state the Agents view keeps between frames: where every row, header and
//! team's connectors is on its way to ([`Motion`]), and the selection's glass gliding from
//! card to card ([`Glass`]).

use std::collections::HashSet;
use std::sync::Arc;

use egui::Rect;

use crate::agents::model::AgentKey;
use crate::agents::motion::{self, Glide, Openness, Slot};
use crate::agents::view::LaidOut;
use crate::agents::view::layout::{Layout, Placed};
use crate::agents::view::rows::{Row, RowKind, Rows, Section};
use crate::ui::glide::ease_in_out;

/// The selection's glass between frames. It's drawn on its card's rect as the card is
/// drawn that frame (so it opens and closes with the card, on the same motion), blended from
/// where it was when the selection moved there, over [`motion::MOVE`]: the glide is only
/// between cards.
pub(super) struct Glass {
    /// The row it's on.
    pub(super) key: AgentKey,
    /// Where it was (in the list, unscrolled) and how round, when it set off for `key`.
    pub(super) from: (Rect, f32),
    /// When it set off; minus infinity when it's simply there.
    pub(super) start: f64,
    /// Where it was drawn last, and where it was heading.
    pub(super) drawn: (Rect, f32),
    pub(super) target: Rect,
}

impl Glass {
    /// How far it is from `from` to its card, 0 to 1, eased.
    pub(super) fn t(&self, now: f64) -> f32 {
        ease_in_out(((now - self.start) / motion::GLASS_GLIDE).clamp(0.0, 1.0) as f32)
    }
}

/// What it takes to draw a row (also while it fades out after the list lost it): the rows
/// and layout that last had it, and its place in the layout.
pub(super) struct Drawn {
    pub(super) rows: Arc<Rows>,
    pub(super) layout: Arc<Layout>,
    /// Its index in [`Layout::rows`].
    pub(super) at: usize,
}

impl Drawn {
    pub(super) fn placed(&self) -> &Placed {
        &self.layout.rows[self.at]
    }

    pub(super) fn row(&self) -> &Row {
        &self.rows.rows[self.placed().row]
    }
}

/// A team's connectors, with the top of the team's top row they were laid out for.
pub(super) struct Connectors {
    pub(super) top: f32,
    pub(super) slots: Vec<(Rect, bool)>,
}

/// Where everything that moves is.
#[derive(Default)]
pub(super) struct Motion {
    pub(super) rows: Glide<AgentKey, Drawn>,
    /// Each section's header (its rect as laid out, for its x and size); in the narrow list
    /// the height is the whole section's, for its group.
    pub(super) headers: Glide<Section, Rect>,
    pub(super) connectors: Glide<AgentKey, Connectors>,
    /// How open each team is, for its chevron.
    pub(super) teams: Openness<AgentKey>,
}

impl Motion {
    /// Head for `laid`; `animate` false puts everything in place at once.
    pub(super) fn update(&mut self, now: f64, animate: bool, laid: &LaidOut) {
        let (rows, layout) = (&laid.rows, &laid.layout);
        let top_of = |p: &Placed| rows.teams[rows.rows[p.row].team].key;
        let slots = layout
            .rows
            .iter()
            .enumerate()
            .map(|(at, p)| {
                let row = &rows.rows[p.row];
                // A note slides under its Notes row as the group folds, a member under its
                // team's top row.
                let anchor = match row.kind {
                    RowKind::Note | RowKind::NewNote => row.parent.map(|g| rows.rows[g].key()),
                    _ => row.parent.map(|_| top_of(p)),
                };
                Slot {
                    key: row.key(),
                    y: p.rect.top(),
                    h: p.rect.height(),
                    anchor,
                    data: Drawn { rows: Arc::clone(rows), layout: Arc::clone(layout), at },
                }
            })
            .collect();
        let mut closed: HashSet<AgentKey> = rows.teams.iter().filter(|t| t.is_team() && !laid.open.contains(&t.key)).map(|t| t.key).collect();
        let groups: HashSet<AgentKey> = rows.rows.iter().filter(|r| r.kind == RowKind::NotesGroup).map(Row::key).collect();
        closed.extend(groups.iter().filter(|k| !laid.open.contains(k)));
        self.rows.update(now, animate, slots, &closed);

        let headers = layout.headers.iter().map(|(section, r)| Slot { key: *section, y: r.top(), h: r.height(), anchor: None, data: *r }).collect();
        self.headers.update(now, animate, headers, &HashSet::new());

        let connectors = laid
            .connectors
            .iter()
            .map(|(key, c)| Slot { key: *key, y: c.top, h: 0.0, anchor: None, data: Connectors { top: c.top, slots: c.slots.clone() } })
            .collect();
        self.connectors.update(now, animate, connectors, &HashSet::new());

        // A Notes group's chevron turns as a team's does.
        let teams: HashSet<AgentKey> = rows.teams.iter().filter(|t| t.is_team()).map(|t| t.key).chain(groups).collect();
        for key in &teams {
            self.teams.set(now, *key, laid.open.contains(key), animate);
        }
        self.teams.keep(&teams);
    }

    pub(super) fn busy(&self, now: f64) -> bool {
        self.rows.busy(now) || self.headers.busy(now) || self.connectors.busy(now) || self.teams.busy(now)
    }

    pub(super) fn forget_gone(&mut self, now: f64) {
        self.rows.forget_gone(now);
        self.headers.forget_gone(now);
        self.connectors.forget_gone(now);
    }
}
