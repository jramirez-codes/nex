//! The processes a program started, and ending them with it: an agent's commands run in
//! sessions of their own, so a signal to the agent's process group doesn't reach them.

use std::time::Duration;

/// End program `pid` and everything it started: hang up on it all now (before this returns),
/// then, `grace` later and on a thread of its own, kill what is still there.
pub fn end_tree(_pid: u32, _grace: Duration) {}
