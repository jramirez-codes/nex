//! Project notes: markdown notes nex makes for one folder (the folder an agent works in), kept
//! as plain `.md` files in `<dir>/.nex/notes/`, one per note, named by a slug of the note's
//! title. Only files in that folder are notes; markdown elsewhere in the project never is.
//!
//! A note's title is its text's first `# ` heading. Who started it and who last edited it
//! (`you`, or an agent by name), and when, are kept out of the text, in a sidecar
//! (`<dir>/.nex/notes/index.json`), so the `.md` file stays clean markdown. A file changed on
//! disk outside nex (its mtime newer than the recorded edit) reads as edited at that time by
//! nobody in particular. A missing or unreadable index is no error: the notes are still
//! listed, with what the files themselves say.
//!
//! nex (the Agents pane and the note pane) and `nex-host note` (agents, from the command
//! line) both go through here. Times are unix milliseconds ([`crate::util::now_ms`]).
//!
//! ```text
//! text.rs      what a note's text says: its title, slug and checkboxes
//! index.rs     the sidecar (index.json), the folder's own files and its lock
//! listing.rs   listing, reading and finding notes
//! making.rs    making a note, at most once for a key
//! saving.rs    saving a note's text, renaming its file with its title
//! deleting.rs  which note is which, and removing one
//! fresh.rs     the lines agents changed that you haven't read
//! tests/       the tests that need a notes folder
//! ```
//!
//! Start here with [`Note`], then `listing.rs`.

mod deleting;
mod fresh;
mod index;
mod listing;
mod making;
mod saving;
#[cfg(test)]
mod tests;
mod text;

pub use deleting::{Identity, delete, delete_if, find_moved, moved_from};
pub use fresh::{FreshLine, line_hash, seen, version};
pub use listing::{find, list, read, read_with_note};
pub use making::{create, create_keyed, remake, remake_keyed};
pub use saving::{Saved, save, save_over};
pub use text::{checkboxes, slug, title_of};

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where a folder's notes are, under the folder.
pub const DIR: &str = ".nex/notes";
/// The sidecar with the notes' metadata, in [`DIR`].
pub const INDEX: &str = "index.json";

/// The notes folder's own ignore file, so nex's bookkeeping stays out of the notes' repo.
pub const GITIGNORE: &str = ".gitignore";
/// The title of a note made with none.
pub const UNTITLED: &str = "Untitled";

/// Who started or edited a note.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Author {
    /// The person at nex (or at a shell, outside any agent).
    You,
    /// An agent, by its name (`builder`), with its CLI's kind (`claude`, `codex`) when known.
    Agent {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cli: Option<String>,
    },
}

impl Author {
    /// How it's shown: `You`, or the agent's name.
    pub fn label(&self) -> &str {
        match self {
            Author::You => "You",
            Author::Agent { name, .. } => name,
        }
    }
}

/// One note, as listed. Also what the daemon sends of one (`proto::Request::NoteList`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Its file's name in [`DIR`]: `release-checklist.md`. What names it to nex and the CLI.
    pub file: String,
    /// Its title: the text's first `# ` heading, else what the index recorded, else the
    /// file's stem.
    pub title: String,
    /// Who started it; `None` when nothing recorded it (a file with no index entry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<Author>,
    /// When it was started (unix ms; the file's mtime when nothing recorded it).
    pub started_at: u64,
    /// Who last edited it; `None` when it was changed outside nex, or nothing recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_by: Option<Author>,
    /// When it was last edited (unix ms): the recorded edit, or the file's mtime when that's
    /// newer.
    pub edited_at: u64,
    /// Its ticked checkboxes (`- [x]`), and all of them (see [`checkboxes`]).
    #[serde(default)]
    pub checked: usize,
    #[serde(default)]
    pub boxes: usize,
    /// The lines agents changed that you haven't read yet. Only [`read_with_note`]
    /// fills it in: a listing and a save leave it empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fresh: Vec<FreshLine>,
}

/// The folder `dir`'s notes folder: `<dir>/.nex/notes`.
pub fn notes_dir(dir: &Path) -> PathBuf {
    dir.join(DIR)
}

/// `file` is a name in the notes folder: no folders in it, and `.md`.
fn check_name(file: &str) -> io::Result<()> {
    if file.contains('/') || file.contains("..") || !file.ends_with(".md") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{file:?} isn't a note file name")));
    }
    Ok(())
}
