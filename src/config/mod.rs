//! Ghostty-style configuration: a plain `key = value` file in the platform's config folder
//! (`$XDG_CONFIG_HOME/nex/config`, falling back to `~/.config/nex/config`, on Linux and
//! macOS), or the file given with `--config`.
//!
//! Unknown keys are reported on stderr and ignored, so a typo never prevents startup.
//! The file is reloaded when it changes, or on Ctrl+Shift+, (see `app/reload.rs`).
//!
//! - `schema`: the `Config` struct, its enums and their defaults. Start here.
//! - `load`: finding the file, reading it and applying each line.
//! - `tests`: keys, words, defaults and warnings.

mod load;
mod schema;
#[cfg(test)]
mod tests;

pub use load::{modified, set_path};
pub use schema::{AgentShim, AgentsTab, BackgroundStyle, Config, CursorStyle, SshMic, TabAnimation, View};
// Part of `crate::config`, though nothing outside this folder names them today.
#[allow(unused_imports)]
pub use {
    load::{config_path, parse_color},
    schema::TabBar,
};

/// The smallest and largest font size, in points: for the config, zooming a pane and a
/// saved session alike.
pub const FONT_MIN: f32 = 6.0;
pub const FONT_MAX: f32 = 72.0;
