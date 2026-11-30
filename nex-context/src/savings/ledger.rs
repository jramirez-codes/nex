//! Ledgers. [`FileLedger`] credits a call with the whole files it stands in for, under rules
//! that keep the tally honest: a file is credited once per session, at most
//! [`MAX_FILES_PER_CALL`] files per call, only files that can be read, and a call with no file
//! to credit books nothing. Credited calls are persisted through `savings::log`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::Result;
use crate::ctx::Session;
use crate::savings::{CallRecord, Credit, FileTokens, Ledger, log};

/// At most this many files are credited per call.
pub const MAX_FILES_PER_CALL: usize = 8;

/// Keeps the tally in a directory of per-session log files.
pub struct FileLedger {
    dir: PathBuf,
    /// The files already credited, by session id.
    credited: HashMap<String, HashSet<String>>,
}

impl FileLedger {
    pub fn new(dir: PathBuf) -> Self {
        FileLedger { dir, credited: HashMap::new() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Ledger for FileLedger {
    fn record(&mut self, session: &Session, call: &CallRecord<'_>, file_tokens: &FileTokens<'_>) -> Result<Credit> {
        let file = log::session_file(&self.dir, &session.id);
        let credited = self.credited.entry(session.id.clone()).or_insert_with(|| log::read_file(&file).into_iter().flat_map(|e| e.files).collect());

        let mut seen = HashSet::new();
        let (files, tokens): (Vec<String>, Vec<usize>) = call
            .files
            .iter()
            .filter(|f| !credited.contains(*f) && seen.insert(f.as_str()))
            .filter_map(|f| file_tokens(f).map(|n| (f.clone(), n)))
            .take(MAX_FILES_PER_CALL)
            .unzip();
        if files.is_empty() {
            return Ok(Credit { returned_tokens: call.returned_tokens, baseline_tokens: 0 });
        }

        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let entry = log::Entry {
            ts,
            session: session.id.clone(),
            tool: call.tool.to_string(),
            returned_tokens: call.returned_tokens,
            baseline_tokens: tokens.iter().sum(),
            files,
            calls: 1,
        };
        log::append(&file, &entry)?;
        let credit = Credit { returned_tokens: entry.returned_tokens, baseline_tokens: entry.baseline_tokens };
        credited.extend(entry.files);
        Ok(credit)
    }
}

/// Credits nothing and keeps nothing.
pub struct NoopLedger;

impl Ledger for NoopLedger {
    fn record(&mut self, _session: &Session, call: &CallRecord<'_>, _file_tokens: &FileTokens<'_>) -> Result<Credit> {
        Ok(Credit { returned_tokens: call.returned_tokens, baseline_tokens: 0 })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Write;

    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn session(id: &str) -> Session {
        Session { id: id.into() }
    }

    /// Record a call where every file has 100 tokens, except unreadable `missing*` ones.
    /// `asked` counts the files that were counted.
    fn record_counting(ledger: &mut FileLedger, id: &str, names: &[String], asked: &Cell<usize>) -> Result<Credit> {
        let file_tokens = |name: &str| {
            asked.set(asked.get() + 1);
            (!name.starts_with("missing")).then_some(100)
        };
        ledger.record(&session(id), &CallRecord { tool: "outline", returned_tokens: 7, files: names }, &file_tokens)
    }

    fn baseline(ledger: &mut FileLedger, id: &str, names: &[&str]) -> usize {
        record_counting(ledger, id, &files(names), &Cell::new(0)).unwrap().baseline_tokens
    }

    fn lines(file: &Path) -> usize {
        std::fs::read_to_string(file).unwrap().lines().count()
    }

    #[test]
    fn credits_each_file_once_per_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        assert_eq!(ledger.dir(), dir.path());
        assert_eq!(baseline(&mut ledger, "s", &["a.rs", "b.rs"]), 200);
        assert_eq!(baseline(&mut ledger, "s", &["a.rs", "c.rs"]), 100);
        assert_eq!(baseline(&mut ledger, "s", &["a.rs"]), 0);
        assert_eq!(baseline(&mut ledger, "other", &["a.rs"]), 100);
    }

    #[test]
    fn caps_at_eight_files_per_call() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        let names: Vec<String> = (0..10).map(|n| format!("f{n}.rs")).collect();
        let asked = Cell::new(0);
        let credit = record_counting(&mut ledger, "s", &names, &asked).unwrap();
        assert_eq!(credit, Credit { returned_tokens: 7, baseline_tokens: 800 });
        assert_eq!(asked.get(), MAX_FILES_PER_CALL);
        let credit = record_counting(&mut ledger, "s", &names, &asked).unwrap();
        assert_eq!(credit.baseline_tokens, 200);
        assert_eq!(asked.get(), 10);
        let entries = log::read_file(&log::session_file(dir.path(), "s"));
        assert_eq!(entries[0].files, names[..8]);
        assert_eq!(entries[1].files, names[8..]);
    }

    #[test]
    fn a_call_with_no_new_file_books_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        let file = log::session_file(dir.path(), "s");
        let credit = record_counting(&mut ledger, "s", &[], &Cell::new(0)).unwrap();
        assert_eq!(credit, Credit { returned_tokens: 7, baseline_tokens: 0 });
        assert!(!file.exists());
        assert_eq!(baseline(&mut ledger, "s", &["a.rs"]), 100);
        let asked = Cell::new(0);
        let credit = record_counting(&mut ledger, "s", &files(&["a.rs"]), &asked).unwrap();
        assert_eq!(credit, Credit { returned_tokens: 7, baseline_tokens: 0 });
        assert_eq!(asked.get(), 0);
        assert_eq!(lines(&file), 1);
    }

    #[test]
    fn unreadable_files_are_not_credited() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        let file = log::session_file(dir.path(), "s");
        assert_eq!(baseline(&mut ledger, "s", &["missing.rs"]), 0);
        assert!(!file.exists());
        assert_eq!(baseline(&mut ledger, "s", &["missing.rs", "a.rs"]), 100);
        assert_eq!(log::read_file(&file)[0].files, ["a.rs"]);
        // Not remembered: a later call asks about it again.
        let asked = Cell::new(0);
        record_counting(&mut ledger, "s", &files(&["missing.rs"]), &asked).unwrap();
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn duplicates_within_a_call_count_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        let asked = Cell::new(0);
        let credit = record_counting(&mut ledger, "s", &files(&["a.rs", "a.rs", "b.rs", "a.rs"]), &asked).unwrap();
        assert_eq!(credit.baseline_tokens, 200);
        assert_eq!(asked.get(), 2);
        assert_eq!(log::read_file(&log::session_file(dir.path(), "s"))[0].files, ["a.rs", "b.rs"]);
    }

    #[test]
    fn persists_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        assert_eq!(baseline(&mut ledger, "s", &["a.rs", "b.rs"]), 200);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let entries = log::read_file(&log::session_file(dir.path(), "s"));
        assert_eq!(entries.len(), 1);
        assert!((now - entries[0].ts).abs() <= 5);
        let expected = log::Entry {
            ts: entries[0].ts,
            session: "s".into(),
            tool: "outline".into(),
            returned_tokens: 7,
            baseline_tokens: 200,
            files: files(&["a.rs", "b.rs"]),
            calls: 1,
        };
        assert_eq!(entries[0], expected);

        let mut reopened = FileLedger::new(dir.path().into());
        assert_eq!(baseline(&mut reopened, "s", &["a.rs", "b.rs"]), 0);
        assert_eq!(baseline(&mut reopened, "s", &["a.rs", "c.rs"]), 100);
    }

    #[test]
    fn concurrent_appends_from_threads() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for t in 0..8 {
                let path = dir.path();
                scope.spawn(move || {
                    let mut ledger = FileLedger::new(path.into());
                    for n in 0..200 {
                        assert_eq!(baseline(&mut ledger, "s", &[&format!("t{t}-{n}.rs")]), 100);
                    }
                });
            }
        });
        let file = log::session_file(dir.path(), "s");
        let entries = log::read_file(&file);
        assert_eq!(entries.len(), 1600);
        assert_eq!(lines(&file), 1600);
        let found: HashSet<String> = entries.into_iter().flat_map(|e| e.files).collect();
        let expected: HashSet<String> = (0..8).flat_map(|t| (0..200).map(move |n| format!("t{t}-{n}.rs"))).collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn a_corrupt_line_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = FileLedger::new(dir.path().into());
        let file = log::session_file(dir.path(), "s");
        baseline(&mut ledger, "s", &["a.rs"]);
        baseline(&mut ledger, "s", &["b.rs"]);
        let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        f.write_all(b"{not json\n").unwrap();
        baseline(&mut ledger, "s", &["c.rs"]);
        assert_eq!(log::read_file(&file).len(), 3);
        let mut reopened = FileLedger::new(dir.path().into());
        assert_eq!(baseline(&mut reopened, "s", &["a.rs", "b.rs", "c.rs"]), 0);
    }

    #[test]
    fn write_errors_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("f");
        std::fs::write(&blocker, "").unwrap();
        let mut ledger = FileLedger::new(blocker.join("ledger"));
        let names = files(&["a.rs"]);
        assert!(record_counting(&mut ledger, "s", &names, &Cell::new(0)).is_err());
        // Still an error, not an Ok crediting nothing: the file wasn't marked credited.
        assert!(record_counting(&mut ledger, "s", &names, &Cell::new(0)).is_err());
    }
}
