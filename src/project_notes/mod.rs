//! Project notes: markdown notes for the folder an agent works in, shown as a Notes group
//! in that agent's card in the Agents pane and opened as a note pane with a live-preview
//! markdown editor. The notes themselves (files in `<dir>/.nex/notes`, their metadata) are
//! `nex_host::notes`, shared with `nex-host note`, the agents' command.
//!
//! Not to be confused with the Agents pane's host notices (`agents/view/state/notes.rs` takes
//! their clicks and swipes, `agents/view/paint/notices.rs` lays them out and draws them).
//!
//! # The parts
//!
//! - [`store`]: where a folder is ([`Folder`]: this machine or an ssh host), and reading and
//!   writing its notes there. Every call blocks, so the others make them from background jobs,
//!   except a closing pane's last write of a note on this machine, which is normally made on
//!   the spot.
//! - `library` ([`Library`]): each watched folder's notes, listed again every few seconds, for
//!   the Agents pane's rows. It also runs the deletes.
//! - [`pane`]: one open note. It loads the text, saves it as you type, and takes in what
//!   whoever else writes the file changes.
//! - `merge`: what I typed and what someone else wrote meanwhile, as one text.
//! - [`editor`]: the live-preview markdown editor inside the pane: the text, the caret, the
//!   keys and the drawing. It knows nothing of files.
//!
//! # From disk to screen, and back
//!
//! 1. The app gives [`Library::watch`] the folders its agents work in. The library lists
//!    those on this machine through [`store::list`], and each host's in one request through
//!    [`store::list_on`]; the Agents pane draws a row for each note.
//! 2. Clicking a row opens a [`pane::NotePane`], whose first job reads the file with
//!    [`store::read`].
//! 3. When the text is in, the pane hands it to its [`editor::Editor`], which draws it every
//!    frame from [`pane::NotePane::paint`].
//! 4. Typing changes the editor's text. Shortly after the last change the pane writes it with
//!    [`store::save_over`], which refuses if the file no longer holds what the pane last read;
//!    the pane then merges the two texts and saves the result the same way.
//! 5. The saved note goes back to the app from [`pane::NotePane::poll`], and
//!    [`Library::put`] updates its row without waiting for the next listing.
//!
//! Start with [`store`] for the words used everywhere (`Folder`, `Host`), then
//! [`pane::NotePane`].

pub mod editor;
mod library;
mod merge;
pub mod pane;
pub mod store;

pub use library::Library;
pub use nex_host::notes::{Author, Note};
pub use store::Folder;
