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

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fs4::fs_std::FileExt;
use serde::{Deserialize, Serialize};

use crate::model::{Edge, FileRecord, Node, RawRef};
use crate::{Error, Result};

/// The first bytes of every snapshot file.
pub const MAGIC: [u8; 8] = *b"NEXCTXS\0";

/// Bump when [`Snapshot`] (or anything in it) changes shape: a file of another version is
/// rebuilt, not misread.
pub const FORMAT_VERSION: u32 = 3;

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
    /// The Go modules (directory, module path from its go.mod) the edges were resolved with
    /// (`index::resolve::go_modules`): when they change, every edge is resolved again.
    pub go_modules: Vec<(String, String)>,
    /// The [`RESOLVER_VERSION`](crate::index::resolve::RESOLVER_VERSION) the edges were resolved
    /// by: when it isn't the running code's, every edge is resolved again.
    pub resolver_version: u32,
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
    /// The payload hash from the header (zeros if the file is too short to have one). Length,
    /// mtime and inode can all repeat (a freed inode reused within one mtime tick by a snapshot
    /// of the same size); the hash of a different payload doesn't.
    pub hash: [u8; 32],
}

impl FileId {
    /// The id of a file with metadata `meta` whose first bytes are `head`.
    pub fn of(meta: &std::fs::Metadata, head: &[u8]) -> FileId {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let inode = 0;
        let hash = head.get(HEADER_LEN - 32..HEADER_LEN).and_then(|h| h.try_into().ok()).unwrap_or_default();
        FileId { len: meta.len(), modified: meta.modified().ok(), inode, hash }
    }
}

/// The snapshot file's bytes: header and payload.
pub fn encode(snap: &Snapshot) -> Result<Vec<u8>> {
    let payload = postcard::to_stdvec(snap).map_err(|e| Error::Encode(e.to_string()))?;
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(blake3::hash(&payload).as_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// The snapshot in `bytes`, after checking everything in the header.
pub fn decode(bytes: &[u8]) -> std::result::Result<Snapshot, DecodeError> {
    let rest = bytes.strip_prefix(&MAGIC).ok_or(DecodeError::BadMagic)?;
    // The version comes first: another format's header may be laid out differently after it.
    let (version, rest) = rest.split_first_chunk::<4>().ok_or(DecodeError::Length)?;
    let found = u32::from_le_bytes(*version);
    if found != FORMAT_VERSION {
        return Err(DecodeError::Version { found, expected: FORMAT_VERSION });
    }
    let (len, rest) = rest.split_first_chunk::<8>().ok_or(DecodeError::Length)?;
    let (hash, payload) = rest.split_first_chunk::<32>().ok_or(DecodeError::Length)?;
    if payload.len() as u64 != u64::from_le_bytes(*len) {
        return Err(DecodeError::Length);
    }
    if blake3::hash(payload).as_bytes() != hash {
        return Err(DecodeError::Checksum);
    }
    postcard::from_bytes(payload).map_err(|e| DecodeError::Payload(e.to_string()))
}

/// The id of the file at `path` now, `None` when there is none. Reads only its header.
pub fn file_id(path: &Path) -> Result<Option<FileId>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    let mut head = Vec::with_capacity(HEADER_LEN);
    file.take(HEADER_LEN as u64).read_to_end(&mut head)?;
    Ok(Some(FileId::of(&meta, &head)))
}

/// Read the snapshot at `path`: `None` when there is no file, else the id of the file read and
/// its decoded contents (or why they don't decode). The id and the bytes come from the same open
/// file, so they always match.
pub fn read(path: &Path) -> Result<Option<(FileId, std::result::Result<Snapshot, DecodeError>)>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let id = FileId::of(&meta, &bytes);
    Ok(Some((id, decode(&bytes))))
}

/// Replace the file at `path` with `bytes` atomically: write a temporary file in the same
/// directory, fsync it, rename it over `path`, and (on Unix) fsync the directory. Returns the
/// new file's id. The temporary file is removed if anything fails.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<FileId> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let tmp = dir.join(temp_name(path));
    let id = replace_via(&tmp, path, bytes).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    // Make the rename durable. Some filesystems refuse to fsync a directory.
    #[cfg(unix)]
    let _ = File::open(dir).and_then(|d| d.sync_all());
    Ok(id)
}

/// A temporary file name next to `path` that no other call, thread or process is using.
fn temp_name(path: &Path) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().map_or("snapshot".into(), |n| n.to_string_lossy());
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let n = nanos + u128::from(COUNTER.fetch_add(1, Ordering::Relaxed));
    format!(".{name}.tmp-{}-{n}", std::process::id())
}

/// Remove every temporary file of [`write_atomic`] left next to `path`, ignoring errors, and
/// return how many were removed. Only call it while holding the write lock ([`lock`]): writers
/// create temporary files only under it, so any found then belongs to a writer that was killed.
pub fn remove_stale_temps(path: &Path) -> usize {
    let Some(name) = path.file_name() else { return 0 };
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let prefix = format!(".{}.tmp-", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&prefix) && std::fs::remove_file(e.path()).is_ok()).count()
}

/// Write `bytes` to the new file `tmp`, fsync it and rename it over `path`.
fn replace_via(tmp: &Path, path: &Path, bytes: &[u8]) -> Result<FileId> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    let id = FileId::of(&file.metadata()?, bytes);
    drop(file);
    std::fs::rename(tmp, path)?;
    Ok(id)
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
    file: File,
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

/// Take the write lock for the snapshot at `path`, waiting for any other writer (in this
/// process or another) to drop theirs. Creates the lock file if needed.
pub fn lock(path: &Path) -> Result<WriteLock> {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path(path))?;
    FileExt::lock_exclusive(&file)?;
    Ok(WriteLock { file })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::*;
    use crate::model::{EdgeKind, NodeKind, Span};

    fn node(name: &str, doc: Option<&str>) -> Node {
        Node {
            id: format!("src/a.rs::{name}"),
            kind: NodeKind::Function,
            name: name.into(),
            qual_name: name.into(),
            file: "src/a.rs".into(),
            span: Span { start_line: 1, end_line: 3, start_byte: 0, end_byte: 40 },
            signature: format!("fn {name}()"),
            doc: doc.map(Into::into),
        }
    }

    #[test]
    fn a_rewrite_of_the_same_size_and_mtime_has_another_id() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.snap");
        let mut a = sample();
        std::fs::write(&path, encode(&a).unwrap()).unwrap();
        let when = std::fs::metadata(&path).unwrap().modified().unwrap();
        let before = file_id(&path).unwrap().unwrap();
        a.generation += 1;
        // Same length, same inode (written in place), mtime put back: only the hash differs.
        std::fs::write(&path, encode(&a).unwrap()).unwrap();
        File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
        let after = file_id(&path).unwrap().unwrap();
        assert_eq!((before.len, before.modified, before.inode), (after.len, after.modified, after.inode));
        assert_ne!(before, after);
        assert_eq!(read(&path).unwrap().unwrap().0, after, "read and file_id agree");
    }

    fn sample() -> Snapshot {
        Snapshot {
            generation: 7,
            edges_stale: true,
            files: vec![FileRecord {
                path: "src/a.rs".into(),
                lang: "rust".into(),
                hash: "abc123".into(),
                extractor: "v1".into(),
                bytes: 80,
                lines: 6,
                tokens: 20,
            }],
            nodes: vec![node("a", Some("Calls b.")), node("b", None)],
            refs: vec![RawRef {
                kind: EdgeKind::Calls,
                from: "src/a.rs::a".into(),
                name: "b".into(),
                qualifier: None,
                file: "src/a.rs".into(),
                line: 2,
            }],
            edges: vec![Edge { kind: EdgeKind::Calls, from: "src/a.rs::a".into(), to: "src/a.rs::b".into(), confidence: 0.9 }],
            go_modules: vec![(String::new(), "example.com/m".into())],
            resolver_version: 5,
        }
    }

    fn sample_bytes() -> Vec<u8> {
        encode(&sample()).unwrap()
    }

    /// `encode(&sample())`, in hex.
    const GOLDEN: &str = concat!(
        "4e4558435458530003000000be00000000000000b2140ab83fc70f087e3593448aaa42cfa191d325f5fa990fcb11a33b",
        "c0c3cd25070101087372632f612e7273047275737406616263313233027631500614020b7372632f612e72733a3a6108",
        "01610161087372632f612e72730103002806666e20612829010843616c6c7320622e0b7372632f612e72733a3a620801",
        "620162087372632f612e72730103002806666e206228290001000b7372632f612e72733a3a61016200087372632f612e",
        "72730201000b7372632f612e72733a3a610b7372632f612e72733a3a626666663f01000d6578616d706c652e636f6d2f",
        "6d05",
    );

    #[test]
    fn the_snapshot_encoding_is_pinned() {
        let hex: String = sample_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, GOLDEN, "the snapshot encoding changed: bump FORMAT_VERSION, then update GOLDEN");
    }

    #[test]
    fn remove_stale_temps_removes_only_this_files_temps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.snap");
        let stale = [temp_name(&path), ".index.snap.tmp-1-1".to_string()];
        let kept = ["index.snap", "index.snap.lock", "other.tmp-1", ".other.snap.tmp-1-1", "index.snap.tmp-1-1"];
        for name in stale.iter().map(String::as_str).chain(kept) {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        assert_eq!(remove_stale_temps(&path), 2);
        assert!(stale.iter().all(|name| !dir.path().join(name).exists()));
        assert!(kept.iter().all(|name| dir.path().join(name).exists()));
        assert_eq!(remove_stale_temps(&path), 0);
        assert_eq!(remove_stale_temps(&dir.path().join("missing/index.snap")), 0);
    }

    #[test]
    fn encode_then_decode_round_trips() {
        for s in [sample(), Snapshot::default()] {
            assert_eq!(decode(&encode(&s).unwrap()), Ok(s));
        }
    }

    #[test]
    fn header_layout() {
        let bytes = sample_bytes();
        assert_eq!(bytes[..8], MAGIC);
        assert_eq!(bytes[8..12], FORMAT_VERSION.to_le_bytes());
        assert_eq!(bytes[12..20], ((bytes.len() - HEADER_LEN) as u64).to_le_bytes());
    }

    #[test]
    fn bad_magic() {
        let mut bytes = sample_bytes();
        bytes[0] ^= 1;
        assert_eq!(decode(&bytes), Err(DecodeError::BadMagic));
        assert_eq!(decode(&[]), Err(DecodeError::BadMagic));
        assert_eq!(decode(b"NEX"), Err(DecodeError::BadMagic));
    }

    #[test]
    fn other_version() {
        let mut bytes = sample_bytes();
        bytes[8..12].copy_from_slice(&99u32.to_le_bytes());
        assert_eq!(decode(&bytes), Err(DecodeError::Version { found: 99, expected: FORMAT_VERSION }));
    }

    #[test]
    fn truncated_and_trailing() {
        let mut bytes = sample_bytes();
        assert_eq!(decode(&bytes[..bytes.len() - 1]), Err(DecodeError::Length));
        for end in [8, 11, 12, 20, HEADER_LEN - 1] {
            assert_eq!(decode(&bytes[..end]), Err(DecodeError::Length), "first {end} bytes");
        }
        bytes.push(0);
        assert_eq!(decode(&bytes), Err(DecodeError::Length));
    }

    #[test]
    fn flipped_payload_byte_fails_the_checksum() {
        let mut bytes = sample_bytes();
        *bytes.last_mut().unwrap() ^= 1;
        assert_eq!(decode(&bytes), Err(DecodeError::Checksum));
    }

    #[test]
    fn garbage_payload_with_a_valid_header() {
        let payload = [0xff; 16];
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(blake3::hash(&payload).as_bytes());
        bytes.extend_from_slice(&payload);
        assert!(matches!(decode(&bytes), Err(DecodeError::Payload(_))));
    }

    #[test]
    fn read_missing_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join("index.snap")).unwrap().is_none());
    }

    #[test]
    fn file_id_missing_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(file_id(&dir.path().join("index.snap")).unwrap(), None);
    }

    #[test]
    fn write_atomic_then_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.snap");
        let id = write_atomic(&path, &sample_bytes()).unwrap();
        assert_eq!(read(&path).unwrap(), Some((id, Ok(sample()))));
        assert_eq!(file_id(&path).unwrap(), Some(id));

        write_atomic(&path, &encode(&Snapshot::default()).unwrap()).unwrap();
        assert_ne!(file_id(&path).unwrap(), Some(id));
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let name = entry.unwrap().file_name();
            assert!(!name.to_string_lossy().contains(".tmp-"), "left behind: {name:?}");
        }
    }

    #[test]
    fn write_atomic_into_a_missing_dir_fails_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_atomic(&dir.path().join("missing/index.snap"), b"x").is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn lock_excludes_a_second_locker() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.snap");
        let held = Arc::new(AtomicBool::new(false));
        let first = std::thread::spawn({
            let (path, held) = (path.clone(), held.clone());
            move || {
                let guard = lock(&path).unwrap();
                held.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(200));
                held.store(false, Ordering::SeqCst);
                drop(guard);
            }
        });
        while !held.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        let _second = lock(&path).unwrap();
        assert!(!held.load(Ordering::SeqCst));
        assert!(lock_path(&path).exists());
        first.join().unwrap();
    }
}
