//! The application: one window, its tabs and split panes, and everything that acts on them.
//!
//! Start with `state.rs` (the [`App`] struct: everything a window holds) and `frame.rs` (what
//! runs each frame, in order). `App`'s methods live in the file for their concern:
//!
//! - `state`: the `App` struct and `App::new`.
//! - `frame`: the frame loop, eframe's entry points.
//! - `poll`: terminal output, process names and the config file, watched in the background.
//! - `draw`: the window's backdrop, connect screen, bars, panes, toasts and title.
//! - `attention`: bells and agents that want the user, and their notifications.
//! - `closing`: what happens once the last tab is gone.
//! - `actions`: what the user can ask for, shared by input and chrome, and carrying it out.
//! - `launch`: what the command line hands the first panes; `links`: `nex://` links.
//! - `reload`: applying the config again; `restore/`: the saved session.
//! - `input/`: keys, mouse, touch, zoom. `chrome/`: title bar, sidebar, keyboard button.
//! - `workspace/`: tabs and panes. `animation/`: motion. `connect/`: the connect screen.
//! - `ssh/`: remote hosts, uploads, the shared microphone.
//! - `tests/`: whole-app tests, driven through egui.
//!
//! `App`'s state is grouped the same way (`InputState`, `Chrome`, `LaunchState`, `Timers`,
//! `FrameLayout`, `Animations`, `AgentsState`, `SshState`, `SessionState`, `TabSet`).

mod actions;
mod animation;
mod attention;
mod chrome;
mod closing;
mod connect;
mod draw;
mod frame;
mod input;
mod launch;
mod links;
mod poll;
mod reload;
pub mod restore;
mod ssh;
mod state;
#[cfg(test)]
mod tests;
pub(crate) mod workspace;

use egui::Color32;

use crate::ui::theme::white_alpha;

/// The press and hold timings, for the touch controls outside `app` (the file explorer, `ui::motion::hold`).
pub(crate) use input::press;
pub use state::App;

use draw::header_height;

// What `tests/` reaches in the files above.
#[cfg(test)]
use actions::Action;
#[cfg(test)]
use draw::clear_color_changed;
#[cfg(test)]
use poll::{HIDDEN_POLL_INTERVAL, PROC_READS_HERE, PROCESS_POLL_INTERVAL};

const TITLEBAR_HEIGHT: f32 = 46.0;
const PANE_GAP: f32 = 8.0;
const WINDOW_RADIUS: u8 = 14;
const WINDOW_BORDER: Color32 = white_alpha(22);
