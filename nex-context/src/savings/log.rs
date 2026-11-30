//! The ledger's files. Each session appends to its own `<dir>/<session id>.jsonl`, one
//! [`Entry`] per credited call, each written with a single `O_APPEND` write so that concurrent
//! `serve` processes never interleave lines. Readers skip lines they can't parse.
//!
//! One file per session would grow without bound, so [`compact`] folds the files of old sessions
//! into one, [`COMPACTED`]. A compacted entry sums one tool's calls in one window of
//! [`COMPACT_WINDOW_SECS`]. It has no `files`: the per-session de-duplication that reads them
//! only needs the files of live sessions.
//!
//! Compaction is idempotent. [`COMPACTED`] also records, per session file, how many of its bytes
//! it already holds, and readers skip those bytes, so a session file left behind (a failed
//! delete, a kill after the rename) is never counted twice; the next compaction finishes it. A
//! session file is deleted only while its lock is held, and [`append`] writes under the same lock
//! after checking the path is still the file it opened, so no append lands in a deleted file.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fs4::fs_std::FileExt;
use serde::{Deserialize, Serialize};

/// Overrides where the ledger lives (tests, or a ledger kept somewhere else).
pub const DIR_ENV: &str = "NEX_CONTEXT_LEDGER_DIR";

/// File extension of a session's ledger file.
pub const EXT: &str = "jsonl";

/// The file [`compact`] folds old sessions into. It is a `.jsonl` like the sessions, so readers
/// and `--reset` treat it as one.
pub const COMPACTED: &str = "compacted.jsonl";

/// Session files untouched for this long are folded into [`COMPACTED`].
pub const COMPACT_AFTER_SECS: u64 = 2 * 86_400;

/// Compacted entries are summed per tool in windows of this many seconds (15 min, so every real
/// UTC offset still splits days exactly).
pub const COMPACT_WINDOW_SECS: i64 = 900;

/// One credited call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// When, in seconds since the Unix epoch (UTC).
    pub ts: i64,
    pub session: String,
    pub tool: String,
    /// Tokens in the encoded response.
    pub returned_tokens: usize,
    /// Tokens of the whole files credited.
    pub baseline_tokens: usize,
    /// The files credited by this call.
    pub files: Vec<String>,
    /// How many calls this entry stands for: 1, or more for an entry [`compact`] merged.
    /// Absent (old lines) means 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub calls: usize,
}

fn one() -> usize {
    1
}

fn is_one(calls: &usize) -> bool {
    *calls == 1
}

impl Entry {
    pub fn saved_tokens(&self) -> usize {
        self.baseline_tokens.saturating_sub(self.returned_tokens)
    }
}

/// Where the ledger lives: `$NEX_CONTEXT_LEDGER_DIR` when set, else `nex-context/ledger` under
/// the user data dir: `$XDG_DATA_HOME` (else `~/.local/share`) on Linux and other Unix,
/// `~/Library/Application Support` on macOS, `%APPDATA%` on Windows. `None` when none is known.
pub fn ledger_dir() -> Option<PathBuf> {
    let var = |key: &str| std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var(DIR_ENV) {
        return Some(dir);
    }
    let data = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        match var("XDG_DATA_HOME") {
            Some(dir) if dir.is_absolute() => dir,
            _ => var("HOME")?.join(".local/share"),
        }
    };
    Some(data.join("nex-context").join("ledger"))
}

/// The ledger file of `session` in `dir`. Characters that can't be in a file name become `_`.
pub fn session_file(dir: &Path, session: &str) -> PathBuf {
    let name: String = session.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' }).collect();
    dir.join(format!("{name}.{EXT}"))
}

/// Append `entry` as one line to `file` (creating it and its directory), in a single write,
/// holding the file's lock (see the module docs).
pub fn append(file: &Path, entry: &Entry) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    // Compaction may delete the file between the open and the lock: then open it again.
    for _ in 0..3 {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
        FileExt::lock_exclusive(&f)?;
        if is_at(&f, file) {
            return f.write_all(line.as_bytes());
        }
    }
    Err(std::io::Error::other(format!("{} kept being deleted while appending", file.display())))
}

/// Whether `path` still names the open file `f`.
#[cfg(unix)]
fn is_at(f: &std::fs::File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (f.metadata(), std::fs::metadata(path)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// Whether `path` still names the open file `f`. Only its owner's process recreates a session
/// file, so a path that exists is the file.
#[cfg(not(unix))]
fn is_at(_f: &std::fs::File, path: &Path) -> bool {
    path.exists()
}

/// The entries in `file`, skipping lines that don't parse. A missing file has none.
pub fn read_file(file: &Path) -> Vec<Entry> {
    std::fs::read(file).map(|bytes| parse(&bytes)).unwrap_or_default()
}

/// The entries in the bytes of a ledger file.
fn parse(bytes: &[u8]) -> Vec<Entry> {
    bytes.split(|&b| b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect()
}

/// Every session's entries in `dir`, in no particular order, each counted once: the bytes of a
/// session file that [`COMPACTED`] already holds are skipped. A missing dir has none.
pub fn read_dir(dir: &Path) -> Vec<Entry> {
    let (mut entries, folded) = read_compacted(dir).unwrap_or_default();
    for file in session_files(dir) {
        let Some(name) = session_name(&file) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let skip = folded.get(name).map_or(0, |&n| usize::try_from(n).unwrap_or(usize::MAX).min(bytes.len()));
        entries.extend(parse(&bytes[skip..]));
    }
    entries
}

/// A line of [`COMPACTED`] saying it holds the first `bytes` bytes of session file `folded`.
#[derive(Debug, Serialize, Deserialize)]
struct Folded {
    folded: String,
    bytes: u64,
}

/// What [`COMPACTED`] holds: its entries, and how many bytes of each session file (by file name)
/// they include. A missing file holds nothing; any other read error is an error.
fn read_compacted(dir: &Path) -> std::io::Result<(Vec<Entry>, BTreeMap<String, u64>)> {
    let bytes = match std::fs::read(dir.join(COMPACTED)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e),
    };
    let (mut entries, mut folded) = (Vec::new(), BTreeMap::new());
    for line in bytes.split(|&b| b == b'\n') {
        if let Ok(entry) = serde_json::from_slice::<Entry>(line) {
            entries.push(entry);
        } else if let Ok(mark) = serde_json::from_slice::<Folded>(line) {
            folded.insert(mark.folded, mark.bytes);
        }
    }
    Ok((entries, folded))
}

/// The file name of session file `file`; `None` for [`COMPACTED`] itself.
fn session_name(file: &Path) -> Option<&str> {
    file.file_name().and_then(|n| n.to_str()).filter(|n| *n != COMPACTED)
}

/// The session files in `dir`, sorted.
pub fn session_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> =
        read.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == EXT)).collect();
    files.sort();
    files
}

/// Fold the session files in `dir` last modified more than [`COMPACT_AFTER_SECS`] before `now`
/// (seconds since the epoch) into [`COMPACTED`]: one entry per (window, tool) with summed
/// tokens and `calls`, no files, session `"compacted"`, `ts` the window's start. The existing
/// compacted entries are re-folded with them, and only the bytes of each session file not yet
/// folded are read. Writes a temp file in `dir` and renames it over [`COMPACTED`], then deletes
/// the session files it now holds whole, each under its lock. Skips (`Ok(0)`) when another
/// process holds the compaction lock. Returns how many session files were folded.
pub fn compact(dir: &Path, now: i64) -> std::io::Result<usize> {
    // Look before locking, so that nothing is written when there is nothing to do.
    if old_sessions(dir, now).is_empty() {
        return Ok(0);
    }
    let lock = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(".compact.lock"))?;
    // Held until `lock` is dropped.
    if !FileExt::try_lock_exclusive(&lock)? {
        return Ok(0);
    }
    // Listed again: the previous holder of the lock may have folded them.
    let old = old_sessions(dir, now);
    if old.is_empty() {
        return Ok(0);
    }

    // A read error stops here: going on would delete or overwrite entries that weren't counted.
    let (mut entries, mut folded) = read_compacted(dir)?;
    // Marks of session files that are gone are done with.
    folded.retain(|name, _| dir.join(name).exists());
    // Each old session file, locked until the end so no append slips in before its delete.
    let mut held = Vec::new();
    for path in old {
        let Some(name) = session_name(&path).map(str::to_string) else {
            continue;
        };
        let mut f = match std::fs::OpenOptions::new().read(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        FileExt::lock_exclusive(&f)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut bytes)?;
        let done = folded.get(&name).map_or(0, |&n| usize::try_from(n).unwrap_or(usize::MAX).min(bytes.len()));
        // Whole lines only.
        let end = done + bytes[done..].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        entries.extend(parse(&bytes[done..end]));
        folded.insert(name, end as u64);
        held.push((path, f, end == bytes.len()));
    }

    let mut text = String::new();
    for entry in fold(&entries) {
        text.push_str(&serde_json::to_string(&entry).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    for (name, bytes) in &folded {
        text.push_str(&serde_json::to_string(&Folded { folded: name.clone(), bytes: *bytes }).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    let temp = dir.join(".compacted.tmp");
    let mut f = std::fs::File::create(&temp)?;
    f.write_all(text.as_bytes())?;
    // On disk before the sessions it replaces are deleted.
    f.sync_all()?;
    drop(f);
    std::fs::rename(&temp, dir.join(COMPACTED))?;

    // A file that can't be deleted stays, marked as folded: readers skip it, the next run retries.
    let count = held.len();
    for (path, f, whole) in held {
        if whole {
            let _ = std::fs::remove_file(&path);
        }
        drop(f);
    }
    Ok(count)
}

/// The session files in `dir`, other than [`COMPACTED`], that are old enough to fold at `now`.
fn old_sessions(dir: &Path, now: i64) -> Vec<PathBuf> {
    let cutoff = u64::try_from(now).ok().and_then(|now| now.checked_sub(COMPACT_AFTER_SECS));
    let Some(cutoff) = cutoff.and_then(|secs| UNIX_EPOCH.checked_add(Duration::from_secs(secs))) else {
        return Vec::new();
    };
    let untouched = |file: &PathBuf| std::fs::metadata(file).and_then(|m| m.modified()).is_ok_and(|at: SystemTime| at < cutoff);
    session_files(dir).into_iter().filter(|f| f.file_name().is_some_and(|name| name != COMPACTED) && untouched(f)).collect()
}

/// `entries` summed per (window, tool), in that order.
fn fold(entries: &[Entry]) -> Vec<Entry> {
    let mut sums: BTreeMap<(i64, &str), Entry> = BTreeMap::new();
    for entry in entries {
        let start = entry.ts.div_euclid(COMPACT_WINDOW_SECS).saturating_mul(COMPACT_WINDOW_SECS);
        let sum = sums.entry((start, &entry.tool)).or_insert_with(|| Entry {
            ts: start,
            session: "compacted".to_string(),
            tool: entry.tool.clone(),
            returned_tokens: 0,
            baseline_tokens: 0,
            files: Vec::new(),
            calls: 0,
        });
        sum.returned_tokens = sum.returned_tokens.saturating_add(entry.returned_tokens);
        sum.baseline_tokens = sum.baseline_tokens.saturating_add(entry.baseline_tokens);
        sum.calls = sum.calls.saturating_add(entry.calls);
    }
    sums.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: usize) -> Entry {
        Entry {
            ts: 1_700_000_000 + n as i64,
            session: "s".into(),
            tool: "t".into(),
            returned_tokens: n,
            baseline_tokens: 10 * n,
            files: vec![format!("f{n}.rs")],
            calls: 1,
        }
    }

    /// A time on a window boundary.
    const WINDOW: i64 = 1_700_000_100;
    /// When the compaction tests run.
    const NOW: i64 = WINDOW + 30 * 86_400;

    fn call(ts: i64, tool: &str, returned: usize, baseline: usize) -> Entry {
        Entry { ts, tool: tool.into(), returned_tokens: returned, baseline_tokens: baseline, ..entry(0) }
    }

    fn merged(ts: i64, tool: &str, returned: usize, baseline: usize, calls: usize) -> Entry {
        Entry { session: "compacted".into(), files: vec![], calls, ..call(ts, tool, returned, baseline) }
    }

    /// Write `entries` as the file of `session`, last modified `age` seconds before [`NOW`].
    fn write_session(dir: &Path, session: &str, age: u64, entries: &[Entry]) -> PathBuf {
        let file = session_file(dir, session);
        for e in entries {
            append(&file, e).unwrap();
        }
        let modified = UNIX_EPOCH + Duration::from_secs(NOW as u64 - age);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(modified).unwrap();
        file
    }

    /// The summed returned tokens, baseline tokens and calls of everything in `dir`.
    fn sums(dir: &Path) -> (usize, usize, usize) {
        read_dir(dir).iter().fold((0, 0, 0), |(r, b, c), e| (r + e.returned_tokens, b + e.baseline_tokens, c + e.calls))
    }

    #[test]
    fn calls_is_only_written_when_not_one() {
        let old = r#"{"ts":1,"session":"s","tool":"t","returned_tokens":2,"baseline_tokens":3,"files":["a.rs"]}"#;
        let parsed: Entry = serde_json::from_str(old).unwrap();
        assert_eq!(parsed.calls, 1);
        assert_eq!(serde_json::to_string(&parsed).unwrap(), old);
        let many = Entry { calls: 3, ..parsed };
        let line = serde_json::to_string(&many).unwrap();
        assert!(line.ends_with(r#""calls":3}"#), "{line}");
        assert_eq!(serde_json::from_str::<Entry>(&line).unwrap(), many);
    }

    #[test]
    fn compacts_old_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let old = COMPACT_AFTER_SECS + 1;
        let next = WINDOW + COMPACT_WINDOW_SECS;
        let a = write_session(dir.path(), "a", old, &[call(WINDOW, "a", 1, 10), call(WINDOW + 5, "b", 2, 20)]);
        let b = write_session(dir.path(), "b", old, &[call(next - 1, "a", 3, 30), call(next, "a", 4, 40)]);
        let fresh = write_session(dir.path(), "fresh", COMPACT_AFTER_SECS, &[call(WINDOW, "a", 5, 50)]);
        let fresh_bytes = std::fs::read(&fresh).unwrap();
        let before = sums(dir.path());

        assert_eq!(compact(dir.path(), NOW).unwrap(), 2);
        assert!(!a.exists() && !b.exists());
        assert_eq!(std::fs::read(&fresh).unwrap(), fresh_bytes);
        let target = dir.path().join(COMPACTED);
        assert_eq!(read_file(&target), [merged(WINDOW, "a", 4, 40, 2), merged(WINDOW, "b", 2, 20, 1), merged(next, "a", 4, 40, 1)]);
        assert_eq!(session_files(dir.path()), [target.clone(), fresh]);
        assert_eq!(sums(dir.path()), before);

        // The next batch is folded into the entries already there.
        let c = write_session(dir.path(), "c", old, &[call(WINDOW + 7, "a", 6, 60)]);
        let before = sums(dir.path());
        assert_eq!(compact(dir.path(), NOW).unwrap(), 1);
        assert!(!c.exists());
        assert_eq!(read_file(&target), [merged(WINDOW, "a", 10, 100, 3), merged(WINDOW, "b", 2, 20, 1), merged(next, "a", 4, 40, 1)]);
        assert_eq!(sums(dir.path()), before);
    }

    /// Mark `file` last modified `age` seconds before [`NOW`].
    fn age(file: &Path, age: u64) {
        let modified = UNIX_EPOCH + Duration::from_secs(NOW as u64 - age);
        std::fs::File::options().write(true).open(file).unwrap().set_modified(modified).unwrap();
    }

    #[test]
    fn a_session_file_left_behind_is_not_counted_twice() {
        let dir = tempfile::tempdir().unwrap();
        let old = COMPACT_AFTER_SECS + 1;
        let a = write_session(dir.path(), "a", old, &[call(WINDOW, "a", 1, 10), call(WINDOW + 5, "a", 2, 20)]);
        let bytes = std::fs::read(&a).unwrap();
        let before = sums(dir.path());
        assert_eq!(compact(dir.path(), NOW).unwrap(), 1);
        let compacted = std::fs::read(dir.path().join(COMPACTED)).unwrap();

        // As if the delete failed, or the process died after the rename.
        std::fs::write(&a, &bytes).unwrap();
        age(&a, old);
        assert_eq!(sums(dir.path()), before);
        // The next run finishes the job without folding it again.
        assert_eq!(compact(dir.path(), NOW).unwrap(), 1);
        assert!(!a.exists());
        assert_eq!(read_file(&dir.path().join(COMPACTED)), read_file_bytes(&compacted));
        assert_eq!(sums(dir.path()), before);
        // Its mark goes once the file is gone.
        write_session(dir.path(), "b", old, &[call(WINDOW, "b", 1, 1)]);
        compact(dir.path(), NOW).unwrap();
        let text = std::fs::read_to_string(dir.path().join(COMPACTED)).unwrap();
        assert!(!text.contains("a.jsonl"), "{text}");
    }

    #[test]
    fn an_append_to_a_folded_file_is_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        let old = COMPACT_AFTER_SECS + 1;
        let a = write_session(dir.path(), "a", old, &[call(WINDOW, "a", 1, 10)]);
        let bytes = std::fs::read(&a).unwrap();
        compact(dir.path(), NOW).unwrap();
        // Left behind, then the session resumes.
        std::fs::write(&a, &bytes).unwrap();
        append(&a, &call(WINDOW + 1, "a", 2, 20)).unwrap();
        assert_eq!(sums(dir.path()), (3, 30, 2));
        age(&a, old);
        assert_eq!(compact(dir.path(), NOW).unwrap(), 1);
        assert!(!a.exists());
        assert_eq!(sums(dir.path()), (3, 30, 2));
        assert_eq!(read_file(&dir.path().join(COMPACTED)), [merged(WINDOW, "a", 3, 30, 2)]);
    }

    #[test]
    fn a_deleted_file_is_no_longer_where_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let f = std::fs::File::create(&path).unwrap();
        assert!(is_at(&f, &path));
        std::fs::remove_file(&path).unwrap();
        assert!(!is_at(&f, &path));
        std::fs::File::create(&path).unwrap();
        #[cfg(unix)]
        assert!(!is_at(&f, &path), "a new file at the path is another file");
    }

    fn read_file_bytes(bytes: &[u8]) -> Vec<Entry> {
        parse(bytes)
    }

    #[test]
    fn nothing_old_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write_session(dir.path(), "fresh", 60, &[entry(1)]);
        assert_eq!(compact(dir.path(), NOW).unwrap(), 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert_eq!(compact(&dir.path().join("nope"), NOW).unwrap(), 0);
    }

    #[test]
    fn a_held_lock_skips_compaction() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_session(dir.path(), "a", COMPACT_AFTER_SECS + 1, &[entry(1)]);
        let lock = std::fs::File::create(dir.path().join(".compact.lock")).unwrap();
        FileExt::lock_exclusive(&lock).unwrap();
        assert_eq!(compact(dir.path(), NOW).unwrap(), 0);
        assert!(file.exists() && !dir.path().join(COMPACTED).exists());
        drop(lock);
        assert_eq!(compact(dir.path(), NOW).unwrap(), 1);
    }

    #[test]
    fn appends_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = session_file(&dir.path().join("deep/er"), "s");
        append(&file, &entry(1)).unwrap();
        append(&file, &entry(2)).unwrap();
        assert_eq!(read_file(&file), [entry(1), entry(2)]);
        assert_eq!(read_dir(&dir.path().join("deep/er")), [entry(1), entry(2)]);
    }

    #[test]
    fn skips_lines_that_dont_parse() {
        let dir = tempfile::tempdir().unwrap();
        let file = session_file(dir.path(), "s");
        append(&file, &entry(1)).unwrap();
        let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        f.write_all(b"{\"ts\": 1, \"half\n\xff\xfe not json\n\n").unwrap();
        append(&file, &entry(2)).unwrap();
        assert_eq!(read_file(&file), [entry(1), entry(2)]);
    }

    #[test]
    fn missing_files_and_dirs_are_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_file(&dir.path().join("nope.jsonl")).is_empty());
        assert!(read_dir(&dir.path().join("nope")).is_empty());
    }

    #[test]
    fn only_jsonl_files_are_sessions() {
        let dir = tempfile::tempdir().unwrap();
        append(&session_file(dir.path(), "b"), &entry(2)).unwrap();
        append(&session_file(dir.path(), "a"), &entry(1)).unwrap();
        std::fs::write(dir.path().join("notes.txt"), serde_json::to_string(&entry(3)).unwrap()).unwrap();
        assert_eq!(session_files(dir.path()), [dir.path().join("a.jsonl"), dir.path().join("b.jsonl")]);
    }

    #[test]
    fn session_file_names_are_safe() {
        assert_eq!(session_file(Path::new("d"), "12-34"), Path::new("d").join("12-34.jsonl"));
        assert_eq!(session_file(Path::new("d"), "../x/y"), Path::new("d").join(".._x_y.jsonl"));
    }
}
