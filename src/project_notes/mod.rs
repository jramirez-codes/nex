//! Project notes: markdown notes for the folder an agent works in, shown as a Notes group
//! in that agent's card in the Agents pane and opened as a note pane with a live-preview
//! markdown editor. The notes themselves (files in `<dir>/.nex/notes`, their metadata) are
//! `nex_host::notes`, shared with `nex-host note`, the agents' command.
//!
//! Not to be confused with the Agents pane's host notices (`agents/view/notes.rs`).
//!
//! `library` (each watched folder's notes, listed in the background, for the Agents pane),
//! `editor/` (the live-preview editor: its line model and its drawing and keys), `pane` (the
//! note pane: one note, its byline, saving as you type).

// TEMP(notes build): until every part is merged; the lead removes these.
#![allow(dead_code, unused_imports)]

pub mod editor;
mod library;
pub mod pane;

pub use library::Library;
pub use nex_host::notes::{Author, Note};
