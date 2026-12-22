//! What's on screen ([`Viewing`](crate::agents::model::Viewing)) as the list shows it: a
//! row's `Tab N` is in the accent color while its agent is on screen (the painter asks
//! [`Viewing::of`](crate::agents::model::Viewing::of)), and a closed team opens when one of
//! its members comes into view, so its row is there to see ([`teams_to_open`]). There's no
//! "Viewing" pill or ring any more.

use crate::agents::AgentsPane;
use crate::agents::model::{Agent, AgentKey, Seen, Viewing};
use crate::agents::view::Frame;
use crate::agents::view::rows::{Row, Rows};

/// The teams to open now that `viewing` is on screen (it was `was`), by their top row's key:
/// each with a member (not its top row) that has just come into view, unless the pane
/// showing that member is the one showing the agent that started it (one look never marks
/// two rows). Only a change opens a team, so one you close stays closed while you keep
/// looking.
pub(in crate::agents::view) fn teams_to_open(viewing: &Viewing, was: &Viewing, rows: &Rows) -> Vec<AgentKey> {
    if viewing == was {
        return Vec::new();
    }
    let new = |row: &Row| {
        let parent = row.parent.map(|p| &*rows.rows[p].agent);
        seen_under(viewing, &row.agent, parent).is_some() && seen_under(was, &row.agent, parent).is_none()
    };
    rows.teams.iter().filter(|t| t.is_team() && rows.rows[t.members()].iter().any(new)).map(|t| t.key).collect()
}

/// How a member `a`, started by `parent` (when that's in its team), is on screen: as it is,
/// unless the pane showing it is the one showing the agent that started it, which is marked
/// instead, so one look never marks two rows.
pub(in crate::agents::view) fn seen_under(viewing: &Viewing, a: &Agent, parent: Option<&Agent>) -> Option<Seen> {
    if parent.is_some_and(|p| p.shown_pane() == a.shown_pane()) {
        return None;
    }
    viewing.of(a)
}

impl AgentsPane {
    /// How the row of `key` (showing `agent`) is on screen, eased: how far in its Viewing
    /// mark is (0 to 1), how far toward the focused pane's look, and whether the pane showing
    /// it is pinned. A member's `parent` (the agent that started it) is marked instead when
    /// one pane shows both. A team's card is marked as its top row is.
    pub(in crate::agents::view) fn seen(f: &Frame, key: AgentKey, agent: &Agent, parent: Option<&Agent>) -> (f32, f32, bool) {
        let seen = seen_under(f.viewing, agent, parent);
        let time = if f.animate { 0.2 } else { 0.0 };
        let ctx = f.ui.ctx();
        let shown = ctx.animate_bool_with_time(f.id(("seen", key)), seen.is_some(), time);
        let primary = ctx.animate_bool_with_time(f.id(("seen-primary", key)), seen == Some(Seen::Primary), time);
        (shown, primary, f.viewing.pinned(agent))
    }
}
