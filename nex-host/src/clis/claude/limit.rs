//! Whether a conversation's latest turn stopped on a usage limit, and when that resets.
//! Claude Code writes it in the transcript (`projects/<folder>/<session id>.jsonl`, JSON
//! Lines, oldest first): an `assistant` line flagged as an API error, followed only by
//! bookkeeping lines. The file can be huge, so it's read from the end.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde_json::Value;

use crate::clis::UsageLimit;
use crate::clis::claude::valid_id;

/// How much is read at a time, going backwards.
const BLOCK: u64 = 64 * 1024;

/// How far back from the end a deciding line is looked for.
const MOST: u64 = 8 * 1024 * 1024;

/// A reset earlier than this before the limit was hit is junk (ms).
const RESET_EARLY: u64 = 5 * 60 * 1000;

/// A reset later than this after the limit was hit is junk (ms).
const RESET_LATE: u64 = 35 * 24 * 60 * 60 * 1000;

/// What a `user` line's text starts with when it's a slash command or a `!` shell command,
/// which is no turn.
const COMMANDS: [&str; 7] = [
    "<command-name>",
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<local-command-caveat>",
    "<bash-input>",
    "<bash-stdout>",
    "<bash-stderr>",
];

/// The usage limit conversation `id`, run in `cwd`, is stopped on, with Claude Code's
/// config folder at `home`.
pub(super) fn usage_limit(home: &Path, cwd: &str, id: &str) -> Option<UsageLimit> {
    if !valid_id(id) {
        return None;
    }
    let mut file = File::open(super::subagents::transcript_file(home, cwd, id)?).ok()?;
    let line = last_turn(&mut file)?;
    if !is_limit(&line) {
        return None;
    }
    match line["timestamp"].as_str().and_then(unix_ms) {
        Some(at) => Some(UsageLimit { at, resets_at: resets_at(&line, at) }),
        None => {
            let modified = file.metadata().ok()?.modified().ok()?;
            let at = u64::try_from(modified.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()?;
            Some(UsageLimit { at, resets_at: None })
        }
    }
}

/// The last line of `file` that is part of a turn.
fn last_turn(file: &mut File) -> Option<Value> {
    let mut pos = file.seek(SeekFrom::End(0)).ok()?;
    let stop = pos.saturating_sub(MOST);
    // The line being put together: its pieces, the last one in the file first.
    let mut pieces: Vec<Vec<u8>> = Vec::new();
    while pos > stop {
        let size = BLOCK.min(pos - stop);
        pos -= size;
        let mut block = vec![0; usize::try_from(size).ok()?];
        file.seek(SeekFrom::Start(pos)).ok()?;
        file.read_exact(&mut block).ok()?;
        let mut parts = block.rsplit(|&b| b == b'\n').peekable();
        while let Some(part) = parts.next() {
            pieces.push(part.to_vec());
            // The block's first part may begin in the block before.
            if parts.peek().is_none() && pos > 0 {
                break;
            }
            let line: Vec<u8> = pieces.drain(..).rev().flatten().collect();
            if let Some(turn) = turn(&line) {
                return Some(turn);
            }
        }
    }
    None
}

/// `line` as JSON, if it's part of a turn: not bookkeeping, a sidechain's line, a slash
/// command or a line cut short.
fn turn(line: &[u8]) -> Option<Value> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let kind = v["type"].as_str()?;
    if !matches!(kind, "assistant" | "user") || v["isSidechain"] == true {
        return None;
    }
    let command = kind == "user" && v["message"]["content"].as_str().is_some_and(|text| COMMANDS.iter().any(|c| text.starts_with(c)));
    (!command).then_some(v)
}

/// Whether the turn's line says a usage limit stopped it.
fn is_limit(line: &Value) -> bool {
    line["type"] == "assistant" && line["isApiErrorMessage"] == true && line["error"] == "rate_limit" && line["apiError"] == "usage_limit_reached"
}

/// When the limit hit at `at` resets (unix ms), if the line says so sensibly.
fn resets_at(line: &Value, at: u64) -> Option<u64> {
    let quota = &line["quotaLimits"];
    if quota["status"] != "rejected" {
        return None;
    }
    let reset = quota["resetsAt"].as_u64()?.checked_mul(1000)?;
    (reset >= at.saturating_sub(RESET_EARLY) && reset <= at.saturating_add(RESET_LATE)).then_some(reset)
}

/// `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, from 1970 on, in unix ms.
fn unix_ms(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let b = whole.as_bytes();
    if b.len() != 19 || [b[4], b[7], b[10], b[13], b[16]] != *b"--T::" {
        return None;
    }
    let number = |from: usize, to: usize| b[from..to].iter().try_fold(0u64, |n, c| c.is_ascii_digit().then(|| n * 10 + u64::from(c - b'0')));
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u64::from(leap),
        _ => return None,
    };
    if year < 1970 || !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let ms = match fraction {
        None => 0,
        Some(f) if !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()) => {
            f.bytes().chain(std::iter::repeat(b'0')).take(3).fold(0, |n, c| n * 10 + u64::from(c - b'0'))
        }
        Some(_) => return None,
    };
    // Days from civil: years start in March, so that the leap day is a year's last.
    let y = if month <= 2 { year - 1 } else { year };
    let of_era = y % 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = y / 400 * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    const ID: &str = "4c4075db-1701-4574-82f5-7b6f9e0e0882";
    const CWD: &str = "/home/u/code/app";
    /// `STAMP` in unix ms, and a reset an hour or so later in unix seconds.
    const STAMP: &str = "2026-12-20T10:02:11.123Z";
    const AT: u64 = 1_797_760_931_123;
    const RESET: u64 = 1_797_765_000;

    /// A config folder with one transcript, removed when dropped.
    struct Config(PathBuf);

    impl Config {
        fn new(name: &str) -> Self {
            let config = Self(crate::testing::tmp(&format!("limit-{name}")));
            std::fs::create_dir_all(config.0.join("projects/-home-u-code-app")).unwrap();
            config
        }

        /// What's found with these lines, each ended by a newline, as the transcript.
        fn read(&self, lines: &[String]) -> Option<UsageLimit> {
            self.read_text(&lines.iter().map(|l| format!("{l}\n")).collect::<String>())
        }

        fn read_text(&self, text: &str) -> Option<UsageLimit> {
            std::fs::write(self.0.join(format!("projects/-home-u-code-app/{ID}.jsonl")), text).unwrap();
            usage_limit(&self.0, CWD, ID)
        }
    }

    impl Drop for Config {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn limit_value(reset: u64) -> Value {
        json!({
            "type": "assistant", "isSidechain": false, "timestamp": STAMP,
            "isApiErrorMessage": true, "error": "rate_limit", "apiError": "usage_limit_reached",
            "quotaLimits": {"status": "rejected", "resetsAt": reset, "rateLimitType": "five_hour"},
            "message": {"role": "assistant", "content": [{"type": "text", "text": "Limit reached"}]},
        })
    }

    fn limit() -> String {
        limit_value(RESET).to_string()
    }

    fn found(reset: Option<u64>) -> Option<UsageLimit> {
        Some(UsageLimit { at: AT, resets_at: reset.map(|r| r * 1000) })
    }

    fn user(content: &str) -> String {
        json!({"type": "user", "message": {"role": "user", "content": content}}).to_string()
    }

    fn bookkeeping() -> Vec<String> {
        ["cost-state", "last-prompt", "api-request-route", "tools-used", "system", "queue-operation"]
            .map(|kind| json!({"type": kind, "note": "é✳日本"}).to_string())
            .to_vec()
    }

    #[test]
    fn a_limit_is_found_behind_bookkeeping() {
        let config = Config::new("behind");
        let mut lines = vec![user("go"), limit()];
        for _ in 0..20 {
            lines.extend(bookkeeping());
        }
        lines.push(String::new());
        assert_eq!(config.read(&lines), found(Some(RESET)));
    }

    #[test]
    fn a_later_turn_ends_the_limit() {
        let config = Config::new("later");
        let answer = json!({"type": "assistant", "message": {"role": "assistant", "content": []}}).to_string();
        let resumed = json!({"type": "user", "isMeta": true, "message": {"content": "continue"}}).to_string();
        for after in [user("and now?"), answer, resumed] {
            assert_eq!(config.read(&[limit(), after]), None);
        }
    }

    #[test]
    fn a_slash_or_shell_command_is_no_turn() {
        let config = Config::new("command");
        let shell = [user("<bash-input>git status</bash-input>"), user("<bash-stdout>clean</bash-stdout><bash-stderr></bash-stderr>")];
        assert_eq!(config.read(&[limit(), shell[0].clone(), shell[1].clone()]), found(Some(RESET)));
        for start in COMMANDS {
            assert_eq!(config.read(&[limit(), user(&format!("{start}/usage"))]), found(Some(RESET)), "{start}");
        }
    }

    #[test]
    fn the_later_of_two_limits_counts() {
        let config = Config::new("two");
        let later = limit_value(RESET + 600).to_string();
        assert_eq!(config.read(&[limit(), user("go on"), later]), found(Some(RESET + 600)));
    }

    #[test]
    fn other_api_errors_are_no_limit() {
        let config = Config::new("other");
        let mut overloaded = limit_value(RESET);
        overloaded["error"] = json!("overloaded_error");
        overloaded.as_object_mut().unwrap().remove("apiError");
        let mut throttled = limit_value(RESET);
        throttled.as_object_mut().unwrap().remove("apiError");
        for last in [overloaded, throttled] {
            assert_eq!(config.read(&[limit(), last.to_string()]), None);
        }
    }

    #[test]
    fn only_a_sensible_reset_is_kept() {
        let config = Config::new("reset");
        let seconds = AT / 1000;
        let junk = [
            json!(null),
            json!(0),
            json!(-1),
            json!(1.5),
            json!("soon"),
            json!(RESET * 1000),
            json!(u64::MAX),
            json!(seconds - 3600),
            json!(seconds + 60 * 86400),
        ];
        for reset in junk {
            let mut line = limit_value(RESET);
            line["quotaLimits"]["resetsAt"] = reset.clone();
            assert_eq!(config.read(&[line.to_string()]), found(None), "{reset}");
        }
        let mut line = limit_value(RESET);
        line["quotaLimits"].as_object_mut().unwrap().remove("resetsAt");
        assert_eq!(config.read(&[line.to_string()]), found(None));
        line.as_object_mut().unwrap().remove("quotaLimits");
        assert_eq!(config.read(&[line.to_string()]), found(None));
        let mut line = limit_value(RESET);
        line["quotaLimits"]["status"] = json!("allowed");
        assert_eq!(config.read(&[line.to_string()]), found(None));
        let weekly = seconds + 6 * 86400;
        assert_eq!(config.read(&[limit_value(weekly).to_string()]), found(Some(weekly)));
    }

    #[test]
    fn an_unreadable_timestamp_gives_the_files_time() {
        let config = Config::new("stamp");
        let mut line = limit_value(RESET);
        line["timestamp"] = json!("yesterday");
        let found = config.read(&[line.to_string()]).unwrap();
        assert!(found.at > 0);
        assert_eq!(found.resets_at, None);
    }

    #[test]
    fn a_cut_line_and_a_sidechain_are_skipped() {
        let config = Config::new("cut");
        let cut = format!("{}\n{{\"type\":\"user\",\"mess", limit());
        assert_eq!(config.read_text(&cut), found(Some(RESET)));
        assert_eq!(config.read_text(&limit()), found(Some(RESET)), "no newline at all");
        let side = json!({"type": "user", "isSidechain": true, "message": {"content": "look"}}).to_string();
        assert_eq!(config.read(&[limit(), side]), found(Some(RESET)));
    }

    #[test]
    fn it_reads_across_blocks_but_not_for_ever() {
        let config = Config::new("blocks");
        let note = json!({"type": "system", "note": "é✳日本".repeat(100)}).to_string();
        let mut long = limit_value(RESET);
        long["message"]["content"][0]["text"] = json!("é✳日本".repeat(20_000));
        let mut lines = vec![user("go"), long.to_string()];
        lines.extend(vec![note.clone(); 200_000 / note.len() + 1]);
        assert_eq!(config.read(&lines), found(Some(RESET)));
        let mut lines = vec![limit()];
        lines.extend(vec![note.clone(); usize::try_from(MOST).unwrap() / note.len() + 1]);
        assert_eq!(config.read(&lines), None);
    }

    #[test]
    fn nothing_to_read() {
        let config = Config::new("nothing");
        assert_eq!(usage_limit(&config.0, CWD, ID), None, "no file");
        assert_eq!(config.read_text(""), None);
        assert_eq!(usage_limit(&config.0, CWD, "../x"), None);
        config.read(&[limit()]);
        assert_eq!(usage_limit(&config.0, "/somewhere/else", ID), found(Some(RESET)), "another project folder");
    }

    #[test]
    fn timestamps_are_parsed() {
        assert_eq!(unix_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_ms("2024-02-29T12:00:00Z"), Some(1_709_208_000_000));
        assert_eq!(unix_ms("2000-03-01T00:00:00.5Z"), Some(951_868_800_500));
        assert_eq!(unix_ms(STAMP), Some(AT));
        assert_eq!(unix_ms("2026-12-20T10:02:11.123456789Z"), Some(AT));
        let junk = [
            "",
            "Z",
            "soon",
            "2026-12-20T10:02:11",
            "2026-12-20T10:02:11+01:00",
            "2026-12-20 10:02:11Z",
            "2025-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-12-00T00:00:00Z",
            "2026-12-20T24:00:00Z",
            "2026-12-20T10:60:00Z",
            "2026-12-20T10:02:60Z",
            "1969-12-31T23:59:59Z",
            "+026-12-20T10:02:11Z",
            "2026-12-20T10:02:11.Z",
            "2026-12-20T10:02:11.1xZ",
            "２０２６-12-20T10:02:11Z",
        ];
        for text in junk {
            assert_eq!(unix_ms(text), None, "{text}");
        }
    }
}
