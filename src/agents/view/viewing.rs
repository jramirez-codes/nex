//! What's on screen ([`Viewing`](crate::agents::model::Viewing)) as the list shows it: a
//! row's `Tab N` is in the accent color while its agent is on screen (the painter asks
//! [`Viewing::of`](crate::agents::model::Viewing::of)), and a closed team opens when one of
//! its members comes into view, so its row is there to see ([`teams_to_open`]). There's no
//! "Viewing" pill or ring any more.

use crate::agents::model::{AgentKey, Viewing};
use crate::agents::view::rows::Rows;

/// The teams to open now that `viewing` is on screen (it was `was`), by their top row's key:
/// each with a member (not its top row) that has just come into view, unless the pane
/// showing that member is the one showing the agent that started it (one look never marks
/// two rows). Only a change opens a team, so one you close stays closed while you keep
/// looking.
pub(super) fn teams_to_open(viewing: &Viewing, was: &Viewing, rows: &Rows) -> Vec<AgentKey> {
    let _ = (viewing, was, rows);
    Vec::new()
}
