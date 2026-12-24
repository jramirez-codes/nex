//! Small helpers every part of nex-host uses (and nex may): always built, not only with the
//! `daemon` feature.
//!
//! - Taking a lock even after a thread panicked while holding it ([`Locked`]): the daemon's
//!   agents, and each agent's screen, are shared by the threads of every agent and every
//!   attached pane. Rust "poisons" a `Mutex` when a thread panics holding it, and
//!   `lock().unwrap()` would then panic in every other thread too: one bug in one session
//!   would take down the daemon and all its agents. A panic happens between two updates of the
//!   data, and everything behind these locks stays usable after a half-done one (at worst a
//!   screen misses a bit of output), so the others carry on instead.
//! - The clock ([`now_ms`]; `nex_host::subagents` re-exports it).
//! - A word for a shell ([`shell_quote`]), a duration typed by a person ([`parse_duration`]),
//!   a file's first line ([`read_first_line`]), the home folder ([`home`]), and the first line
//!   of a message body ([`first_text_line`], [`first_line`]).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub trait Locked<T> {
    /// `lock()`, ignoring poisoning.
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> Locked<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Milliseconds since the Unix epoch (0 for a clock set before it).
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The shells whose `-l -c` works as in sh.
pub const SHELLS: [&str; 7] = ["sh", "bash", "zsh", "dash", "ksh", "mksh", "fish"];

/// `s` as one word for a POSIX shell (and fish): bare when every character is plain
/// (letters, digits, `_./-+:,@%=`, and `~` when `allow_tilde`), else single-quoted:
/// `'it'\''s'`. Leave `allow_tilde` off for a word that was already literal (an argv),
/// on for a path the shell may expand (`~/src`).
pub fn shell_quote(s: &str, allow_tilde: bool) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_./-+:,@%=".contains(c) || (allow_tilde && c == '~');
    if !s.is_empty() && s.chars().all(plain) { s.to_string() } else { format!("'{}'", s.replace('\'', r"'\''")) }
}

/// A duration as a person types it: a whole number, then `ms`, `s`, `m` or `h` (none:
/// seconds), with spaces around either allowed: `500ms`, `30`, ` 10 m `, `1h`. `None` for
/// anything else, or one too long to count.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (n, unit) = s.split_at(split);
    let n: u64 = n.parse().ok()?;
    let secs = |per: u64| n.checked_mul(per).map(Duration::from_secs);
    match unit.trim() {
        "" | "s" => secs(1),
        "ms" => Some(Duration::from_millis(n)),
        "m" => secs(60),
        "h" => secs(3600),
        _ => None,
    }
}

/// The first line of the file at `path`, without its line ending, reading at most `cap`
/// bytes of it (a line longer than that comes back cut). `None` when it can't be read;
/// an empty file's first line is empty.
pub fn read_first_line(path: &Path, cap: u64) -> Option<String> {
    use std::io::{BufRead, Read};
    let f = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    io::BufReader::new(f.take(cap)).read_line(&mut line).ok()?;
    let end = line.trim_end_matches(['\n', '\r']).len();
    line.truncate(end);
    Some(line)
}

/// The user's home folder: `$HOME`.
pub fn home() -> io::Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| io::Error::other("$HOME is unset"))
}

/// The first line of `body` with text on it, trimmed, however long.
pub fn first_text_line(body: &str) -> &str {
    body.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim()
}

/// [`first_text_line`], at most 100 characters: what a reply quotes.
pub fn first_line(body: &str) -> String {
    let line = first_text_line(body);
    let mut out: String = line.chars().take(100).collect();
    if out.len() < line.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_panic_holding_the_lock_leaves_it_usable() {
        let m = Arc::new(Mutex::new(vec![1]));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let mut v = m2.lock().unwrap();
            v.push(2);
            panic!("a bug in one session");
        })
        .join();
        assert!(m.is_poisoned());
        m.locked().push(3);
        assert_eq!(*m.locked(), [1, 2, 3]);
    }

    #[test]
    fn first_lines() {
        assert_eq!(first_line("\n  Review the diff\nmore"), "Review the diff");
        assert!(first_line(&"x".repeat(300)).ends_with('…'));
        assert_eq!(first_text_line(&"x".repeat(300)).len(), 300, "uncut");
    }

    #[test]
    fn durations() {
        let secs = Duration::from_secs;
        assert_eq!(parse_duration("0"), Some(Duration::ZERO));
        assert_eq!(parse_duration("90"), Some(secs(90)));
        assert_eq!(parse_duration("30s"), Some(secs(30)));
        assert_eq!(parse_duration("90m"), Some(secs(5400)));
        assert_eq!(parse_duration("2h"), Some(secs(7200)));
        assert_eq!(parse_duration(" 10m "), Some(secs(600)));
        // What only one of the two old parsers took: `ms` (the pipeline's), a space between
        // the number and its unit (the sleep timer's).
        assert_eq!(parse_duration("500ms"), Some(Duration::from_millis(500)));
        assert_eq!(parse_duration("10 m"), Some(secs(600)));
        // Too long to count: `None` (the sleep timer's), not an overflow (the pipeline's).
        assert_eq!(parse_duration(&format!("{}h", u64::MAX)), None);
        assert_eq!(parse_duration(&format!("{}m", u64::MAX / 60 + 1)), None);
        assert_eq!(parse_duration(&u64::MAX.to_string()), Some(secs(u64::MAX)));
        // A sign: the sleep timer's took `+5` as 5 seconds; neither takes it now.
        for bad in ["", "soon", "m", "+5", "-5", "1.5h", "10M", "1d", "5 ms x", "1hm"] {
            assert_eq!(parse_duration(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn shell_words() {
        for tilde in [false, true] {
            assert_eq!(shell_quote("claude", tilde), "claude");
            assert_eq!(shell_quote("--model=opus", tilde), "--model=opus");
            assert_eq!(shell_quote("a+b,c@d%e:f", tilde), "a+b,c@d%e:f");
            assert_eq!(shell_quote("fix it's tests", tilde), r"'fix it'\''s tests'");
            assert_eq!(shell_quote("", tilde), "''");
            assert_eq!(shell_quote("$HOME", tilde), "'$HOME'");
            assert_eq!(shell_quote("a*b", tilde), "'a*b'");
        }
        // A `~` stays bare only when the shell may expand it.
        assert_eq!(shell_quote("~/src", true), "~/src");
        assert_eq!(shell_quote("~/src", false), "'~/src'");
        assert_eq!(shell_quote("~/my dir", true), "'~/my dir'");
    }

    #[test]
    fn first_line_of_a_file() {
        let dir = std::env::temp_dir().join(format!("nex-host-util-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lines");
        std::fs::write(&file, "{\"a\":1}\r\nsecond\n").unwrap();
        assert_eq!(read_first_line(&file, 1024).as_deref(), Some("{\"a\":1}"));
        assert_eq!(read_first_line(&file, 4).as_deref(), Some("{\"a\""), "cut at the cap");
        std::fs::write(&file, "").unwrap();
        assert_eq!(read_first_line(&file, 1024).as_deref(), Some(""));
        std::fs::write(&file, "only").unwrap();
        assert_eq!(read_first_line(&file, 1024).as_deref(), Some("only"));
        assert_eq!(read_first_line(&dir.join("missing"), 1024), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
