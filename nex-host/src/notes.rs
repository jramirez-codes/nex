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

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where a folder's notes are, under the folder.
pub const DIR: &str = ".nex/notes";
/// The sidecar with the notes' metadata, in [`DIR`].
pub const INDEX: &str = "index.json";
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

/// One note, as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Its file's name in [`DIR`]: `release-checklist.md`. What names it to nex and the CLI.
    pub file: String,
    /// Its title: the text's first `# ` heading, else what the index recorded, else the
    /// file's stem.
    pub title: String,
    /// Who started it; `None` when nothing recorded it (a file with no index entry).
    pub started_by: Option<Author>,
    /// When it was started (unix ms; the file's mtime when nothing recorded it).
    pub started_at: u64,
    /// Who last edited it; `None` when it was changed outside nex, or nothing recorded it.
    pub edited_by: Option<Author>,
    /// When it was last edited (unix ms): the recorded edit, or the file's mtime when that's
    /// newer.
    pub edited_at: u64,
    /// Its ticked checkboxes (`- [x]`), and all of them (see [`checkboxes`]).
    pub checked: usize,
    pub boxes: usize,
}

/// The folder `dir`'s notes folder: `<dir>/.nex/notes`.
pub fn notes_dir(dir: &Path) -> PathBuf {
    dir.join(DIR)
}

/// `title` as a file stem: lowercase ASCII letters and digits, every other run of characters
/// one `-`, none at either end, at most 60 characters; `untitled` when nothing is left.
pub fn slug(title: &str) -> String {
    let _ = title;
    UNTITLED.to_lowercase()
}

/// The text's title: its first line that is a level-1 heading (`# Title`), trimmed, outside
/// fenced code; `None` when it has none or it's empty.
pub fn title_of(text: &str) -> Option<String> {
    let _ = text;
    None
}

/// `(ticked, all)`: the text's checkbox list items (`- [ ]`, `- [x]`, `* [X]`, `1. [ ]`, at
/// any indent), outside fenced code.
pub fn checkboxes(text: &str) -> (usize, usize) {
    let _ = text;
    (0, 0)
}

/// Every note in `dir`, the latest edited first. A folder with no notes folder has none.
pub fn list(dir: &Path) -> io::Result<Vec<Note>> {
    let _ = dir;
    Ok(Vec::new())
}

/// The note `file`'s text.
pub fn read(dir: &Path, file: &str) -> io::Result<String> {
    std::fs::read_to_string(notes_dir(dir).join(file))
}

/// Make a note in `dir` titled `title` (blank: [`UNTITLED`]) by `by` at `now`: its file is
/// `<slug>.md` (`<slug>-2.md`, … when taken) holding `# <title>`, a blank line and `body`
/// (just `body` when it starts with a `# ` heading of its own, whose title it then has).
pub fn create(dir: &Path, title: &str, body: &str, by: &Author, now: u64) -> io::Result<Note> {
    let _ = (dir, title, body, by, now);
    Err(io::Error::other("notes: not built yet"))
}

/// Write `text` as note `file`'s text, edited by `by` at `now`. When its title's slug is no
/// longer the file's, the file is renamed to the new slug (made unique as in [`create`];
/// never over another note). Returns the note, under its file name now.
pub fn save(dir: &Path, file: &str, text: &str, by: &Author, now: u64) -> io::Result<Note> {
    let _ = (dir, file, text, by, now);
    Err(io::Error::other("notes: not built yet"))
}

/// The note `name` names: its file name, its file's stem, or its title (case ignored), in
/// that order.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<Note>> {
    let _ = (dir, name);
    Ok(None)
}
