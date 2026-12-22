//! Tabs and panes: opening and closing them and finding the focused one (here), then one
//! folder per subject: `tabs/` (a tab, the strip of them, going back to the previous one),
//! `panes/` (the pane store, dragging panes, the sticky pane, notes), `draw/` (painting the
//! shown tab's panes, their headers and cell metrics) and `agents/` (which agents run where,
//! and the Agents pane). `layout` is the split tree each tab arranges its panes in.
//! Start with `tabs/tab.rs` and `panes/store.rs`, then `draw/`.
//! The `App` methods here: `spawn` (starting shells), `lookup` (finding tabs and panes), `open`
//! (new tabs and splits), `follow` (Changes panes), `rearrange` (moving panes), `close`.

pub(super) mod agents;
pub(super) mod draw;
pub(crate) mod layout;
pub(super) mod panes;
pub(super) mod tabs;

mod close;
mod follow;
mod lookup;
mod open;
mod rearrange;
mod spawn;

// The paths the rest of the app knew these modules by before they were grouped into folders.
pub(super) use crate::app::workspace::draw::header;
pub(super) use crate::app::workspace::panes::pane_drag;
pub(super) use crate::app::workspace::tabs::{history, tab, tab_set};

/// Where a pane works (a folder, on this machine or an ssh host), as the panes say it.
pub(in crate::app) use crate::remote::machine::Location;
