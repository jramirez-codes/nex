//! The panes themselves: the store that keeps every pane as the kind it is (`store`, where to
//! start), dragging one by its header to another slot or tab (`pane_drag`), the pane pinned
//! into every tab (`sticky`), note panes (`notes`), and running a note's code block in a terminal
//! (`run_code`).

pub(in crate::app) mod notes;
pub(in crate::app) mod pane_drag;
pub(in crate::app) mod run_code;
pub(in crate::app) mod sticky;
pub(in crate::app) mod store;

pub(in crate::app) use crate::app::workspace::panes::store::*;
