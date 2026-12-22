//! The Files and Changes panes in the whole app.
//!
//! - `view`: the explorer view a new Files pane starts in (sidebar, phone). Start here.
//! - `refresh`: which Files panes are reread on the timer.
//! - `git_diff`: Ctrl+G's Changes pane: toggled, drawn, restored, zoomed.
//! - `follow_focus`: the Changes pane following the focused terminal's folder.

mod follow_focus;
mod git_diff;
mod refresh;
mod view;
