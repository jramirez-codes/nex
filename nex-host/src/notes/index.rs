//! The sidecar with the notes' metadata, the notes folder's own files, and its lock.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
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

impl Entry {
    /// Whether nex made or saved the note. One it only read has an entry for the lines it knows,
    /// which says nothing of who started it and when.
    pub(super) fn is_recorded(&self) -> bool {
        self.edited_by.is_some()
    }
}

/// The sidecar's contents.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Index {
    #[serde(default)]
    pub(super) version: u32,
    #[serde(default)]
    pub(super) notes: BTreeMap<String, Entry>,
    /// The highest id a [`Mark`](super::fresh::Mark) was given, 0 before the first: none is given twice.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) last_mark: u64,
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
    std::fs::read_to_string(notes_dir(dir).join(INDEX)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Write the index: to a temporary file in the same folder, then over the real one.
pub(super) fn store_index(dir: &Path, index: &mut Index) -> io::Result<()> {
    index.version = 1;
    let folder = notes_dir(dir);
    let tmp = folder.join(tmp_name(INDEX));
    let json = serde_json::to_string_pretty(index).map_err(io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, folder.join(INDEX))
}
