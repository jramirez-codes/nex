//! The window as a whole: what it saves, when it sleeps, what it paints behind the panes.
//!
//! - `session`: the session snapshot, saved and restored (lazily, tab by tab). Start here.
//! - `idle`: an idle window asks for no repaint; the process poll and when it is armed.
//! - `backdrop`: the wallpaper or solid fill behind the panes.
//! - `launch_warnings`: a config's warnings shown as a toast at launch.

mod backdrop;
mod idle;
mod launch_warnings;
mod session;
