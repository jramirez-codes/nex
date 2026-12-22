//! Every icon nex draws, by where it comes from. The icon-drawing functions are used straight from
//! here (`icons::icon_close(painter, rect, color)`), whichever file draws them.
//!
//! - `codicons`: icons from the embedded icon font (pane headers, window chrome). Start here.
//! - `shapes`: icons drawn as vector shapes (folders, notes, chevrons, check marks).
//! - `connectors`: the outline view's tree lines.
//! - `tile`: the app tiles, their decks, and the running pipeline's glyph.
//! - `process`: which kind of pane a process name means, and the mark in its title.
//! - `file_icons`: the glyph for a file or folder by its name, and measuring glyphs.

mod codicons;
mod connectors;
pub mod file_icons;
pub mod process;
mod shapes;
pub mod tile;

pub use codicons::*;
pub use connectors::*;
pub use process::{AGENTS_PROCESS, DIFF_PROCESS, EXPLORER_PROCESS, NOTE_PROCESS, PIPELINE_PROCESS, title_mark};
pub use shapes::*;
pub use tile::{SIDEBAR_STACK_STEP, STACK_DEPTH, STACK_STEP, app_tile, check, header_glyph, icon_stack, pipeline_phase, sparkle};
