//! [`SnapshotStore`]: the [`Store`] over one snapshot file (see [`format`]), or over memory.
//!
//! Reads go to a [`MemIndex`] and do no I/O: they answer from the snapshot loaded at open, at
//! the last write or at the last [`Store::sync`]. `sync` compares the file's [`FileId`] (length,
//! mtime, inode, payload hash) with the one loaded, and loads the file again if another process
//! replaced it; `serve` syncs once per call, so a long-running one sees every `index` run.
//!
//! A write (`apply`, `apply_and_resolve`, `replace_edges`) takes the write lock, removes the
//! temporary files killed writers left, starts from the latest snapshot (its own, without
//! decoding the file again, when the file is still the one it holds; else read from disk, since
//! another writer has written), changes it, writes it atomically and releases the lock. So
//! concurrent writers in any number of processes never lose each other's changes or leave a
//! half-written file, and readers never wait.
//!
//! A missing, corrupt or other-version file reads as an empty index: every file is indexed
//! again, and the next write replaces the bad file.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::Result;
use crate::lang::Languages;
use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node};
use crate::store::format::{self, FileId, Snapshot};
use crate::store::mem::{self, MemIndex};
use crate::store::{DEFAULT_DIR, NodeEntry, Store, StoreCounts};

/// The index of one repository, in a snapshot file or in memory.
pub struct SnapshotStore {
    root: PathBuf,
    /// The snapshot file; `None` for an in-memory store.
    path: Option<PathBuf>,
    /// What reads see. Behind a `RefCell` because `sync` (`&self`) reloads it when the file
    /// changed.
    state: RefCell<Loaded>,
    /// Set when a sync loaded a snapshot of another generation than the one before it, cleared
    /// by every write: while set, the reads since this store last wrote may have come from
    /// different snapshots, so edges resolved from them can't be trusted as current.
    mixed: Cell<bool>,
}

/// A loaded snapshot and the file it came from.
#[derive(Default)]
struct Loaded {
    index: MemIndex,
    /// `None` when there was no file (or the store is in memory).
    id: Option<FileId>,
    /// The file at `id` didn't decode: `index` is the last good snapshot this store had (or
    /// empty), not that file's contents.
    bad: bool,
}

impl SnapshotStore {
    /// Open the index at `path` for the repository at `root`, creating its directory if needed
    /// (the file itself is written by the first write). A directory named [`DEFAULT_DIR`] gets a
    /// `.gitignore` of `*`, and loses the `index.db` files of the SQLite store that came before.
    pub fn open(root: &Path, path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            let ignore = dir.join(".gitignore");
            if dir.file_name().is_some_and(|n| n == DEFAULT_DIR) {
                if !ignore.exists() {
                    std::fs::write(ignore, "*\n")?;
                }
                // What the SQLite store of earlier versions left: nothing reads it any more.
                for old in ["index.db", "index.db-wal", "index.db-shm"] {
                    let _ = std::fs::remove_file(dir.join(old));
                }
            }
        }
        let state = load(path)?;
        Ok(SnapshotStore { root: root.to_path_buf(), path: Some(path.to_path_buf()), state: RefCell::new(state), mixed: Cell::new(false) })
    }

    /// A throwaway index in memory (for tests).
    pub fn open_in_memory(root: &Path) -> Result<Self> {
        Ok(SnapshotStore { root: root.to_path_buf(), path: None, state: RefCell::new(Loaded::default()), mixed: Cell::new(false) })
    }

    /// Every raw reference in the index (for tests).
    #[cfg(test)]
    pub(crate) fn raw_refs(&self) -> Result<Vec<crate::model::RawRef>> {
        self.read(MemIndex::raw_refs)
    }

    /// The snapshot file, `None` in memory.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Run `f` on the loaded index. No I/O: see [`Store::sync`].
    fn read<T>(&self, f: impl FnOnce(&MemIndex) -> T) -> Result<T> {
        Ok(f(&self.state.borrow().index))
    }

    /// Change the snapshot with `change(snapshot, generation this store last saw)` and store
    /// it: on disk, under the write lock, starting from the latest file. If storing it fails,
    /// the store goes back to what is on disk.
    /// `generation this store last saw` is `None` when the reads since its last write came from
    /// more than one snapshot.
    fn write(&mut self, change: impl FnOnce(&mut Snapshot, Option<u64>)) -> Result<()> {
        let state = self.state.get_mut();
        let seen = Some(state.index.snapshot().generation).filter(|_| !self.mixed.get());
        let Some(path) = &self.path else {
            let mut snap = std::mem::take(&mut state.index).into_snapshot();
            change(&mut snap, seen);
            state.index = MemIndex::new(snap);
            return Ok(());
        };
        let _lock = format::lock(path)?;
        format::remove_stale_temps(path);
        let now = format::file_id(path)?;
        // Whether this store's index was taken apart to build the new one: only when it is the
        // file's own contents, so a failed write can load them back from the file.
        let mut taken = false;
        let mut snap = if now.is_some() && now == state.id {
            // The file is the one this store holds: no need to read it.
            if state.bad {
                // A bad file this store kept its last good snapshot over: that snapshot exists
                // only here, so it is copied, never taken.
                state.index.snapshot().clone()
            } else {
                taken = true;
                std::mem::take(&mut state.index).into_snapshot()
            }
        } else {
            match format::read(path)? {
                Some((_, Ok(snap))) => snap,
                // No file yet: start over.
                None => Snapshot::default(),
                // A bad one: start from the last good snapshot this store has (empty for a store
                // opened on the bad file, so a full `index_repo` rebuilds everything), so a write
                // of a few files never leaves an index of just those files.
                Some((_, Err(_))) => state.index.snapshot().clone(),
            }
        };
        change(&mut snap, seen);
        match format::encode(&snap).and_then(|bytes| format::write_atomic(path, &bytes)) {
            Ok(id) => *state = Loaded { index: MemIndex::new(snap), id: Some(id), bad: false },
            Err(e) => {
                // The change isn't stored. If the index was taken apart to build it, load it back
                // from the file it came from (unchanged: the lock is held); otherwise it is intact.
                if taken {
                    let before = seen;
                    *state = load(path).unwrap_or_default();
                    if before != Some(state.index.snapshot().generation) {
                        self.mixed.set(true);
                    }
                }
                return Err(e);
            }
        }
        self.mixed.set(false);
        Ok(())
    }
}

/// The snapshot at `path`; empty when there is none or it doesn't decode.
fn load(path: &Path) -> Result<Loaded> {
    Ok(match format::read(path)? {
        None => Loaded::default(),
        Some((id, Ok(snap))) => Loaded { index: MemIndex::new(snap), id: Some(id), bad: false },
        Some((id, Err(_))) => Loaded { index: MemIndex::default(), id: Some(id), bad: true },
    })
}

impl Store for SnapshotStore {
    fn root(&self) -> &Path {
        &self.root
    }

    fn sync(&self) -> Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let now = format::file_id(path)?;
        if now != self.state.borrow().id {
            let before = self.state.borrow().index.snapshot().generation;
            match format::read(path)? {
                None => *self.state.borrow_mut() = Loaded::default(),
                Some((id, Ok(snap))) => *self.state.borrow_mut() = Loaded { index: MemIndex::new(snap), id: Some(id), bad: false },
                // Another process wrote a file this one can't read (corrupt, or another
                // version's): keep answering from the last good snapshot rather than an empty
                // one; files changed since still show as stale by their hashes.
                Some((id, Err(_))) => {
                    let mut state = self.state.borrow_mut();
                    state.id = Some(id);
                    state.bad = true;
                }
            }
            if self.state.borrow().index.snapshot().generation != before {
                self.mixed.set(true);
            }
        }
        Ok(())
    }

    fn file_records(&self) -> Result<HashMap<String, FileRecord>> {
        self.read(MemIndex::file_records)
    }

    fn apply(&mut self, upserts: &[FileIndex], removals: &[String]) -> Result<()> {
        self.write(|snap, _| mem::apply_to(snap, upserts, removals))
    }

    fn apply_and_resolve(&mut self, upserts: &[FileIndex], removals: &[String], langs: &Languages) -> Result<()> {
        let root = self.root.clone();
        self.write(|snap, _| mem::apply_and_resolve_to(snap, &root, upserts, removals, langs))
    }

    fn replace_edges(&mut self, edges: &[Edge]) -> Result<()> {
        self.write(|snap, seen| {
            // Another writer applied changes after this store read the nodes the edges were
            // resolved from, or between its reads: store them, but leave them stale for the next
            // run to redo.
            let current = seen == Some(snap.generation);
            mem::replace_edges_in(snap, edges);
            if !current {
                snap.edges_stale = true;
            }
        })
    }

    fn edges_stale(&self) -> Result<bool> {
        self.read(MemIndex::edges_stale)
    }

    fn go_modules_changed(&self) -> Result<bool> {
        self.read(|m| m.go_modules_changed(&self.root))
    }

    fn counts(&self) -> Result<StoreCounts> {
        self.read(MemIndex::counts)
    }

    fn files(&self, prefix: Option<&str>, offset: usize, limit: usize) -> Result<Vec<FileRecord>> {
        self.read(|m| m.files(prefix, offset, limit))
    }

    fn file(&self, path: &str) -> Result<Option<FileRecord>> {
        self.read(|m| m.file(path))
    }

    fn nodes_in_file(&self, path: &str) -> Result<Vec<Node>> {
        self.read(|m| m.nodes_in_file(path))
    }

    fn node(&self, id: &str) -> Result<Option<Node>> {
        self.read(|m| m.node(id))
    }

    fn nodes_named(&self, name: &str, file: Option<&str>, limit: usize) -> Result<Vec<Node>> {
        self.read(|m| m.nodes_named(name, file, limit))
    }

    fn scan_nodes(&self, visit: &mut dyn FnMut(NodeEntry<'_>)) -> Result<()> {
        self.read(|m| m.scan_nodes(visit))
    }

    fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>> {
        self.read(|m| m.edges_to(id, kind, limit))
    }

    fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>> {
        self.read(|m| m.edges_from(id, kind, limit))
    }
}
