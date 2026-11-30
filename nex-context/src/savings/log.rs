//! The ledger's files. Each session appends to its own `<dir>/<session id>.jsonl`, one
//! [`Entry`] per credited call, each written with a single `O_APPEND` write so that concurrent
//! `serve` processes never interleave lines. Readers skip lines they can't parse.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Overrides where the ledger lives (tests, or a ledger kept somewhere else).
pub const DIR_ENV: &str = "NEX_CONTEXT_LEDGER_DIR";

/// File extension of a session's ledger file.
pub const EXT: &str = "jsonl";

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

/// Append `entry` as one line to `file` (creating it and its directory), in a single write.
pub fn append(file: &Path, entry: &Entry) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    f.write_all(line.as_bytes())
}

/// The entries in `file`, skipping lines that don't parse. A missing file has none.
pub fn read_file(file: &Path) -> Vec<Entry> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    bytes.split(|&b| b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect()
}

/// Every session's entries in `dir`, in no particular order. A missing dir has none.
pub fn read_dir(dir: &Path) -> Vec<Entry> {
    session_files(dir).iter().flat_map(|f| read_file(f)).collect()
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
        }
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
