//! Tests that drive the whole `App` through egui frames, grouped by the part of the app they
//! exercise. Start with [`harness`]: every test builds a [`TestApp`] and feeds it frames.
//!
//! - `harness`: [`TestApp`] (an `App` with no window and no saved session), its frames and
//!   input (taps, swipes, clicks, drags, actions), [`TempDir`], and the set-up tests share.
//! - `agents/`: the Agents pane, its viewing marks, agents on ssh hosts, selecting text over an
//!   agent, the attention dot, a gone agent, `nex://` links.
//! - `notes/`: project notes (open, type, delete), note panes in the layout, reading a note.
//! - `input/`: touch and mouse gestures, the keyboard button, the edit menu, moving and
//!   pinning panes, the Back key.
//! - `window/`: the session saved and restored, an idle window, the backdrop, launch warnings.
//! - `explorer/`: the Files pane's view and refresh, the Changes pane and how it follows focus.

mod agents;
mod explorer;
mod harness;
mod input;
mod notes;
mod window;

// Tests elsewhere in `app/` build on the same harness, as `crate::app::tests::TestApp`.
pub(in crate::app) use harness::*;
