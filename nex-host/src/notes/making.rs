//! Making a note: a new file that never overwrites one, at most once for a key.

use std::io::{self, Write};
use std::path::Path;

use super::folders::join;
use super::fresh::Unread;
use super::index::{Entry, Index, ensure_dir, load_index, lock, store_index};
use super::listing::note_of;
use super::outside::Known;
use super::text::{slug, title_of, title_of_leading};
use super::{Author, Note, UNTITLED, notes_dir};

/// Write a new file `file` holding `text`, never over anything: `false`, and nothing written,
/// when the name is taken.
pub(super) fn write_named(dir: &Path, index: &Index, file: &str, text: &str) -> io::Result<bool> {
    if index.notes.contains_key(file) {
        return Ok(false);
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(notes_dir(dir).join(file)) {
        Ok(mut f) => f.write_all(text.as_bytes()).map(|()| true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// Write a new file for `slug` in `folder` (empty: the top) under the first free name, never
/// over anything.
pub(super) fn write_new(dir: &Path, index: &Index, folder: &str, slug: &str, text: &str) -> io::Result<String> {
    for n in 1.. {
        let name = if n == 1 { format!("{slug}.md") } else { format!("{slug}-{n}.md") };
        let file = join(folder, &name);
        if write_named(dir, index, &file, text)? {
            return Ok(file);
        }
    }
    unreachable!("an unbounded loop returns or fails")
}

/// Make a note in `dir` titled `title` (blank: [`UNTITLED`]) by `by` at `now`: its file is
/// `<slug>.md` (`<slug>-2.md`, … when taken) holding `# <title>`, a blank line and `body`
/// (just `body` when it starts with a `# ` heading of its own, whose title it then has).
pub fn create(dir: &Path, title: &str, body: &str, by: &Author, now: u64) -> io::Result<Note> {
    create_keyed(dir, title, body, by, now, None)
}

/// [`create`], made at most once for `key`: when the folder's index records a note made
/// with `key` whose file is still there, that note, unchanged; else a new one, recorded with
/// `key`. A client retrying a make whose answer it lost sends the same key.
pub fn create_keyed(dir: &Path, title: &str, body: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    let title = Some(title.trim()).filter(|t| !t.is_empty()).unwrap_or(UNTITLED);
    let (title, text) = match title_of_leading(body) {
        Some(own) => (own, body.to_string()),
        None if body.is_empty() => (title.to_string(), format!("# {title}\n")),
        None => (title.to_string(), format!("# {title}\n\n{body}")),
    };
    make(dir, title, &text, by, now, key)
}

/// Make a note in `dir` holding exactly `text` (a note's whole text, as a pane had it), by
/// `by` at `now`: titled by its first `# ` heading wherever it is (else [`UNTITLED`]), its
/// file named for that title as in [`create`].
pub fn remake(dir: &Path, text: &str, by: &Author, now: u64) -> io::Result<Note> {
    remake_keyed(dir, text, by, now, None)
}

/// [`remake`], made at most once for `key`, as [`create_keyed`].
pub fn remake_keyed(dir: &Path, text: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    make(dir, title_of(text).unwrap_or_else(|| UNTITLED.to_string()), text, by, now, key)
}

/// Write a new note titled `title` holding `text`, under the folder's lock. With a `key`
/// whose note (recorded in the index) still has its file, that note, and nothing written.
fn make(dir: &Path, title: String, text: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    ensure_dir(dir)?;
    let lock = lock(dir)?;
    let now = now.saturating_add(lock.waited);
    let mut index = load_index(dir);
    if let Some(k) = key {
        for (file, entry) in &index.notes {
            if entry.key.as_deref() != Some(k) {
                continue;
            }
            if let Ok(had) = std::fs::read_to_string(notes_dir(dir).join(file)) {
                return Ok(note_of(file, &had, Some(entry), None));
            }
        }
    }
    let file = write_new(dir, &index, "", &slug(&title), text)?;
    let entry = Entry {
        title,
        started_by: Some(by.clone()),
        started_at: now,
        edited_by: Some(by.clone()),
        edited_at: now,
        key: key.map(String::from),
        unread: Unread::default(),
        known: Some(Known::of(text)),
    };
    let note = note_of(&file, text, Some(&entry), None);
    index.notes.insert(file, entry);
    store_index(dir, &mut index)?;
    Ok(note)
}
