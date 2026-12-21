//! Project notes: markdown notes for the folder an agent works in, shown as a Notes group
//! in that agent's card in the Agents pane and opened as a note pane with a live-preview
//! markdown editor. The notes themselves (files in `<dir>/.nex/notes`, their metadata) are
//! `nex_host::notes`, shared with `nex-host note`, the agents' command.
//!
//! Not to be confused with the Agents pane's host notices (`agents/view/notes.rs`).
//!
//! `store` (where a folder is, [`Folder`]: this machine or an ssh host, and reading and
//! writing its notes there), `library` (each watched folder's notes, listed in the background, for the Agents pane),
//! `editor/` (the live-preview editor: its line model and its drawing and keys), `pane` (the
//! note pane: one note, its byline, saving as you type).

pub mod editor;
mod library;
pub mod pane;
pub mod store;

pub use library::Library;
pub use nex_host::notes::{Author, Note};
pub use store::Folder;
