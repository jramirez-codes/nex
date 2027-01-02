//! The sidecar with the notes' metadata, the notes folder's own files, and its lock.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::fresh::Unread;
use super::outside::Known;
use super::{Author, GITIGNORE, INDEX, notes_dir};

/// What [`ensure_dir`] writes to [`GITIGNORE`]: nex's files, never the notes.
const GITIGNORE_TEXT: &str = "# nex's bookkeeping; the notes (*.md) are yours to commit.\n.lock\nindex.json\n.*.tmp\n";

/// What the index records of one note.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) title: String,
    pub(super) started_by: Option<Author>,
    pub(super) started_at: u64,
    pub(super) edited_by: Option<Author>,
    pub(super) edited_at: u64,
    /// The key the note was made with, see `create_keyed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) key: Option<String>,
    /// The lines agents changed that you haven't read yet, as of the last save or `seen`.
    #[serde(default, skip_serializing_if = "Unread::is_empty")]
    pub(super) unread: Unread,
    /// The lines it had when nex last wrote or read it, to tell what was changed outside nex
    /// since. `None` when an older nex wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) known: Option<Known>,
}

/// The lines of a note nex read but never made or saved, as in its [`Entry`] if it had one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Unrecorded {
    #[serde(default, skip_serializing_if = "Unread::is_empty")]
    pub(super) unread: Unread,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) known: Option<Known>,
}

/// The sidecar's contents.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Index {
    #[serde(default)]
    pub(super) version: u32,
    #[serde(default)]
    pub(super) notes: BTreeMap<String, Entry>,
    /// The notes nex only read. Apart from `notes`, which says who started a note and when, keeps
    /// its name taken, and is all an older nex knows: to that they are notes with no entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) unrecorded: BTreeMap<String, Unrecorded>,
    /// The highest id a [`Mark`](super::fresh::Mark) was given, 0 before the first: none is given twice.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) last_mark: u64,
}

impl Index {
    /// The unread lines of note `file`, recorded or only read.
    pub(super) fn unread(&self, file: &str) -> Option<&Unread> {
        self.notes.get(file).map(|e| &e.unread).or_else(|| self.unrecorded.get(file).map(|u| &u.unread))
    }

    /// The lines note `file` had when nex last wrote or read it.
    pub(super) fn known(&self, file: &str) -> Option<&Known> {
        self.notes.get(file).map(|e| &e.known).or_else(|| self.unrecorded.get(file).map(|u| &u.known))?.as_ref()
    }

    /// Record `file` as `entry`: whatever was known of an unrecorded note by that name is over.
    pub(super) fn record(&mut self, file: String, entry: Entry) {
        self.unrecorded.remove(&file);
        self.notes.insert(file, entry);
    }

    /// Forget note `file`: whether there was anything.
    pub(super) fn forget(&mut self, file: &str) -> bool {
        let unrecorded = self.unrecorded.remove(file).is_some();
        self.notes.remove(file).is_some() || unrecorded
    }

    /// Note `from` is called `to` now: whether that changes anything.
    pub(super) fn rename(&mut self, from: &str, to: &str) -> bool {
        let stale = self.unrecorded.remove(to).is_some();
        if let Some(entry) = self.notes.remove(from) {
            self.unrecorded.remove(from);
            self.notes.insert(to.to_string(), entry);
        } else if let Some(lines) = self.unrecorded.remove(from) {
            self.unrecorded.insert(to.to_string(), lines);
        } else {
            return stale;
        }
        true
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Make `dir`'s notes folder, with a [`GITIGNORE`] for nex's bookkeeping files unless it has
/// one (whatever it holds).
pub(super) fn ensure_dir(dir: &Path) -> io::Result<()> {
    let folder = notes_dir(dir);
    std::fs::create_dir_all(&folder)?;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(GITIGNORE)) {
        Ok(mut f) => f.write_all(GITIGNORE_TEXT.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// A temporary name for writing `target` in the notes folder: dot-first so `list` skips it,
/// and its own for every write, so concurrent writers never share one.
pub(super) fn tmp_name(target: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!(".{target}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// The folder's lock, held until it's dropped: one writer at a time changes the index.
pub(super) struct Lock {
    #[cfg(unix)]
    _file: std::fs::File,
    /// How long taking it waited, in ms: a write's time is the caller's `now` plus this, so
    /// a save that waited isn't taken for an edit made outside nex (see `SLACK_MS`).
    pub(super) waited: u64,
}

/// Take the lock of `dir`'s notes folder (which must exist), waiting for whoever holds it.
#[cfg(unix)]
pub(super) fn lock(dir: &Path) -> io::Result<Lock> {
    let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(notes_dir(dir).join(".lock"))?;
    let start = std::time::Instant::now();
    while !crate::sys::try_lock(&file) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the notes folder is locked by another writer"));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(Lock { _file: file, waited: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX) })
}

/// Without file locks (not unix), writers just go one after another as they happen to.
#[cfg(not(unix))]
pub(super) fn lock(_dir: &Path) -> io::Result<Lock> {
    Ok(Lock { waited: 0 })
}

/// The index of `dir`'s notes; empty when it's missing or doesn't parse.
pub(super) fn load_index(dir: &Path) -> Index {
    try_load_index(dir).unwrap_or_default()
}

/// The index of `dir`'s notes, empty only when there is none: an error when it can't be read or
/// doesn't parse, for a change nobody asked for, which mustn't replace it then.
pub(super) fn try_load_index(dir: &Path) -> io::Result<Index> {
    match std::fs::read_to_string(notes_dir(dir).join(INDEX)) {
        Ok(text) => serde_json::from_str(&text).map_err(io::Error::from),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::default()),
        Err(e) => Err(e),
    }
}

/// Write the index: to a temporary file in the same folder, then over the real one.
pub(super) fn store_index(dir: &Path, index: &mut Index) -> io::Result<()> {
    stage_index(dir, index)?.put()
}

/// An index written to its temporary file, which goes unless it is [`put`](Self::put).
pub(super) struct Staged {
    tmp: PathBuf,
    to: PathBuf,
}

impl Staged {
    /// Put it over the real one.
    pub(super) fn put(self) -> io::Result<()> {
        std::fs::rename(&self.tmp, &self.to)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // Renamed by now, or of no use.
        let _ = std::fs::remove_file(&self.tmp);
    }
}

/// The part of [`store_index`] that can well fail (a full disk), for what is to happen only once
/// that is done.
pub(super) fn stage_index(dir: &Path, index: &mut Index) -> io::Result<Staged> {
    index.version = 1;
    let folder = notes_dir(dir);
    let json = serde_json::to_string_pretty(index).map_err(io::Error::other)?;
    let staged = Staged { tmp: folder.join(tmp_name(INDEX)), to: folder.join(INDEX) };
    std::fs::write(&staged.tmp, json)?;
    Ok(staged)
}
