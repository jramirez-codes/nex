//! Which note is which, whatever its file is called now, and removing one.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::folders::{split, tidy};
use super::index::{load_index, lock, store_index};
use super::listing::list;
use super::{Author, Note, check_path, notes_dir};

/// Where note `old` is now that its file is gone (renamed by a new title, outside this
/// writer): the listed note started at the same time by the same author, if one is. A note
/// nothing had recorded (no `started_by`; its `started_at` is its file's time, which another
/// such note can share) is never followed: `None`.
pub fn find_moved(dir: &Path, old: &Note) -> io::Result<Option<Note>> {
    if old.started_by.is_none() {
        return Ok(None);
    }
    Ok(moved_from(old, list(dir)?))
}

/// The one of `listed` that note `old` became under another name, as [`find_moved`] matches
/// it: for a listing of a folder on another machine too. `None` for a note nothing had
/// recorded.
pub fn moved_from(old: &Note, listed: Vec<Note>) -> Option<Note> {
    old.started_by.as_ref()?;
    listed.into_iter().find(|n| n.file != old.file && n.started_at == old.started_at && n.started_by == old.started_by)
}

/// Delete note `file` of `dir`: its file and its index entry, under the folder's lock. A
/// missing file is `NotFound` (its index entry, if any, is dropped all the same).
pub fn delete(dir: &Path, file: &str) -> io::Result<()> {
    check_path(dir, file)?;
    let folder = notes_dir(dir);
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"));
    if !folder.is_dir() {
        return Err(missing());
    }
    let _lock = lock(dir)?;
    remove_locked(dir, file)
}

/// [`delete`], with the folder's lock held.
fn remove_locked(dir: &Path, file: &str) -> io::Result<()> {
    let gone = match std::fs::remove_file(notes_dir(dir).join(file)) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        // Still there: its entry (author, dates) stays too.
        Err(e) => return Err(e),
    };
    let mut index = load_index(dir);
    // The file is gone either way; an index that can't be written only keeps a stale entry,
    // which `list` ignores, so it never fails a delete that happened.
    if index.notes.remove(file).is_some() {
        let _ = store_index(dir, &mut index);
    }
    if gone {
        tidy(dir, split(file).0);
    }
    if gone { Ok(()) } else { Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"))) }
}

/// Which note a note is, whatever its file is called now: when it was started, and by whom.
/// A file name alone doesn't say: a retitle renames a note, and the next one made or
/// retitled can take the old name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub started_at: u64,
    /// `None` for a note nothing had recorded: then `started_at` is its file's time, which
    /// another such note can share, and which changes when the file is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<Author>,
}

impl Identity {
    pub fn of(note: &Note) -> Identity {
        Identity { started_at: note.started_at, started_by: note.started_by.clone() }
    }

    pub fn is(&self, note: &Note) -> bool {
        note.started_at == self.started_at && note.started_by == self.started_by
    }
}

/// Delete the note `identity` of `dir`, last seen as `file`, and say what its file was
/// called: the check and the delete happen under the folder's lock, so a note that takes
/// the name meanwhile is never the one deleted. When `file` is another note by now, the one
/// asked for is deleted where it is (never one nothing recorded, see [`moved_from`]).
/// `NotFound` when it isn't there; `Other`, saying so, when `file` is there and nothing
/// recorded can tell whether it is the same note.
pub fn delete_if(dir: &Path, file: &str, identity: &Identity) -> io::Result<String> {
    check_path(dir, file)?;
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"));
    if !notes_dir(dir).is_dir() {
        return Err(missing());
    }
    let _lock = lock(dir)?;
    let name = locate(file, identity, list(dir)?)?.file;
    remove_locked(dir, &name)?;
    Ok(name)
}

/// The one of `listed` that is the note `identity`, last seen as `file`: under that name, else
/// where it is now (see [`moved_from`]). The errors are [`delete_if`]'s.
pub(super) fn locate(file: &str, identity: &Identity, listed: Vec<Note>) -> io::Result<Note> {
    let named = listed.iter().find(|n| n.file == file);
    if let Some(note) = named.filter(|n| identity.is(n)) {
        return Ok(note.clone());
    }
    let unrecorded = named.is_some() && identity.started_by.is_none();
    let old = Note {
        file: file.to_string(),
        title: String::new(),
        started_by: identity.started_by.clone(),
        started_at: identity.started_at,
        edited_by: None,
        edited_at: 0,
        checked: 0,
        boxes: 0,
        fresh: Vec::new(),
    };
    match moved_from(&old, listed) {
        Some(note) => Ok(note),
        None if unrecorded => Err(io::Error::other("it changed since you asked, and nothing records which note it is")),
        None => Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"))),
    }
}
