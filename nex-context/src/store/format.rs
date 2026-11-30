//! The snapshot file: the whole index in one file, written atomically.
//!
//! ```text
//! offset  len  field
//! 0       8    MAGIC
//! 8       4    FORMAT_VERSION, u32 little-endian
//! 12      8    payload length in bytes, u64 little-endian
//! 20      32   blake3 hash of the payload
//! 52      n    payload: the Snapshot, postcard-encoded
//! ```
//!
//! A file that fails any check (magic, version, length, hash, payload) decodes to a
//! [`DecodeError`]; the store then treats the index as empty, so the next run indexes every file
//! again. Writes go to a temporary file in the same directory, which is fsynced and then renamed
//! over the snapshot, so a reader sees the old file or the new one, never part of one. Writers
//! serialize on a lock file next to the snapshot ([`lock`]); readers never lock.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::model::{Edge, FileRecord, Node, RawRef};
use crate::{Error, Result};

/// The first bytes of every snapshot file.
pub const MAGIC: [u8; 8] = *b"NEXCTXS\0";

/// Bump when [`Snapshot`] (or anything in it) changes shape: a file of another version is
/// rebuilt, not misread.
pub const FORMAT_VERSION: u32 = 1;

/// The bytes before the payload: magic, version, payload length, payload hash.
pub const HEADER_LEN: usize = 8 + 4 + 8 + 32;

/// Everything in the index. What is on disk, and what [`MemIndex`](super::mem::MemIndex) builds
/// its lookups from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Bumped by every `apply`: which state of the files the edges were resolved against.
    pub generation: u64,
    /// Set by `apply`, cleared by `replace_edges` (see `Store::edges_stale`).
    pub edges_stale: bool,
    /// One record per indexed file, sorted by path, paths unique.
    pub files: Vec<FileRecord>,
    /// Every node, ids unique, in the order they were stored.
    pub nodes: Vec<Node>,
    /// Every raw reference, in the order they were stored.
    pub refs: Vec<RawRef>,
    /// Every resolved edge.
    pub edges: Vec<Edge>,
}

/// Why a file isn't a readable snapshot.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("not a nex-context snapshot")]
    BadMagic,
    #[error("snapshot format version {found}, expected {expected}")]
    Version { found: u32, expected: u32 },
    #[error("snapshot is truncated or has trailing bytes")]
    Length,
    #[error("snapshot checksum mismatch")]
    Checksum,
    #[error("snapshot payload: {0}")]
    Payload(String),
}

/// What identifies one version of the file at a path: it changes whenever the file is replaced.
/// Comparing it is how a reader notices a new snapshot without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId {
    pub len: u64,
    pub modified: Option<SystemTime>,
    /// The inode on Unix; 0 elsewhere.
    pub inode: u64,
}

impl FileId {
    pub fn of(meta: &std::fs::Metadata) -> FileId {
        let _ = meta;
        FileId { len: 0, modified: None, inode: 0 }
    }
}

/// The snapshot file's bytes: header and payload.
pub fn encode(snap: &Snapshot) -> Result<Vec<u8>> {
    let _ = snap;
    Err(Error::NotImplemented("store::format::encode"))
}

/// The snapshot in `bytes`, after checking everything in the header.
pub fn decode(bytes: &[u8]) -> std::result::Result<Snapshot, DecodeError> {
    let _ = bytes;
    Err(DecodeError::BadMagic)
}

/// The id of the file at `path` now, `None` when there is none.
pub fn file_id(path: &Path) -> Result<Option<FileId>> {
    let _ = path;
    Err(Error::NotImplemented("store::format::file_id"))
}

/// Read the snapshot at `path`: `None` when there is no file, else the id of the file read and
/// its decoded contents (or why they don't decode). The id and the bytes come from the same open
/// file, so they always match.
pub fn read(path: &Path) -> Result<Option<(FileId, std::result::Result<Snapshot, DecodeError>)>> {
    let _ = path;
    Err(Error::NotImplemented("store::format::read"))
}

/// Replace the file at `path` with `bytes` atomically: write a temporary file in the same
/// directory, fsync it, rename it over `path`, and (on Unix) fsync the directory. Returns the
/// new file's id. The temporary file is removed if anything fails.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<FileId> {
    let _ = (path, bytes);
    Err(Error::NotImplemented("store::format::write_atomic"))
}

/// The lock file writers of the snapshot at `path` serialize on: `<path>.lock`.
pub fn lock_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".lock");
    PathBuf::from(p)
}

/// An exclusive lock on [`lock_path`]; released when dropped.
#[derive(Debug)]
pub struct WriteLock {
    #[allow(dead_code)]
    file: File,
}

/// Take the write lock for the snapshot at `path`, waiting for any other writer (in this
/// process or another) to drop theirs. Creates the lock file if needed.
pub fn lock(path: &Path) -> Result<WriteLock> {
    let _ = path;
    Err(Error::NotImplemented("store::format::lock"))
}
