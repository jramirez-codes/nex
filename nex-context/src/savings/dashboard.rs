//! `nex-context savings`: what the ledger adds up to, by Today, Last 7 days and All time.
//!
//! [`summarize`] is the pure sum over the ledger's entries; [`run`] compacts and reads them (or
//! deletes them, with `--reset`) and writes the sum as text or JSON.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use serde::Serialize;

use crate::Error;
use crate::savings::log::{self, Entry};
use crate::savings::{localtime, pricing};

/// The `savings` flags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Add a per-tool breakdown to each bucket.
    pub verbose: bool,
    /// Print JSON instead of the text dashboard.
    pub json: bool,
    /// Price USD at this model's input price (default [`crate::savings::pricing::DEFAULT_MODEL`]).
    pub model: Option<String>,
    /// Days are UTC days instead of local ones.
    pub utc: bool,
    /// Delete the ledger instead of showing it.
    pub reset: bool,
}

/// What a set of calls adds up to.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub calls: usize,
    pub returned_tokens: usize,
    pub baseline_tokens: usize,
    pub saved_tokens: usize,
    /// Saved tokens as a percentage of the baseline.
    pub percent: f64,
    pub usd_saved: f64,
}

/// One tool's share of a bucket.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolTotals {
    pub tool: String,
    #[serde(flatten)]
    pub totals: Totals,
}

/// The calls of one period.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bucket {
    pub key: &'static str,
    pub label: &'static str,
    #[serde(flatten)]
    pub totals: Totals,
    /// The per-tool breakdown, when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolTotals>>,
}

/// What `--json` prints. nex-host passes it through, so its shape is a stable contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub version: u32,
    pub model: String,
    pub usd_per_mtok: f64,
    /// `"local"` or `"utc"`.
    pub days: &'static str,
    pub ledger: Option<String>,
    pub buckets: Vec<Bucket>,
}

/// What `--reset --json` prints.
#[derive(Serialize)]
struct Reset {
    reset: bool,
    ledger: String,
    sessions: usize,
}

impl Totals {
    /// Count `entry` in.
    fn add(&mut self, entry: &Entry) {
        self.calls = self.calls.saturating_add(entry.calls);
        self.returned_tokens = self.returned_tokens.saturating_add(entry.returned_tokens);
        self.baseline_tokens = self.baseline_tokens.saturating_add(entry.baseline_tokens);
    }

    /// Fill in `saved_tokens`, `percent` and `usd_saved` from the sums. Saved is over the sums,
    /// not each call's: a call that cost more than its files counts against the others.
    fn finish(&mut self, usd_per_mtok: f64) {
        self.saved_tokens = self.baseline_tokens.saturating_sub(self.returned_tokens);
        self.percent = if self.baseline_tokens == 0 { 0.0 } else { 100.0 * self.saved_tokens as f64 / self.baseline_tokens as f64 };
        self.usd_saved = self.saved_tokens as f64 * usd_per_mtok / 1e6;
    }
}

/// The bucket of `entries`.
fn bucket(key: &'static str, label: &'static str, entries: &[&Entry], usd_per_mtok: f64, verbose: bool) -> Bucket {
    let mut totals = Totals::default();
    let mut by_tool: BTreeMap<&str, Totals> = BTreeMap::new();
    for entry in entries {
        totals.add(entry);
        by_tool.entry(&entry.tool).or_default().add(entry);
    }
    totals.finish(usd_per_mtok);
    let tools = verbose.then(|| {
        let mut tools: Vec<ToolTotals> = by_tool
            .into_iter()
            .map(|(tool, mut totals)| {
                totals.finish(usd_per_mtok);
                ToolTotals { tool: tool.to_string(), totals }
            })
            .collect();
        // Stable, so tools that saved the same stay in name order.
        tools.sort_by_key(|t| std::cmp::Reverse(t.totals.saved_tokens));
        tools
    });
    Bucket { key, label, totals, tools }
}

/// Today, Last 7 days and All time over `entries`, as of `now`. `offset` gives the seconds east
/// of UTC at an instant, which sets where days begin.
pub fn summarize(entries: &[Entry], now: i64, offset: &dyn Fn(i64) -> i64, usd_per_mtok: f64, verbose: bool) -> Vec<Bucket> {
    let day = |ts: i64| ts.saturating_add(offset(ts)).div_euclid(86_400);
    let today = day(now);
    // How many days before today each entry is.
    let aged: Vec<(i64, &Entry)> = entries.iter().map(|e| (today - day(e.ts), e)).collect();
    let within = |keep: &dyn Fn(i64) -> bool| -> Vec<&Entry> { aged.iter().filter(|(age, _)| keep(*age)).map(|&(_, e)| e).collect() };
    vec![
        bucket("today", "Today", &within(&|age| age == 0), usd_per_mtok, verbose),
        bucket("last_7_days", "Last 7 days", &within(&|age| (0..=6).contains(&age)), usd_per_mtok, verbose),
        bucket("all_time", "All time", &within(&|_| true), usd_per_mtok, verbose),
    ]
}

/// Run `savings` over the ledger in `dir` (`None`: no ledger dir is known) at `now` (seconds
/// since the Unix epoch), writing to `out`.
pub fn run(opts: &Options, dir: Option<&Path>, now: i64, out: &mut dyn Write) -> crate::Result<()> {
    if opts.reset {
        return reset(opts.json, dir, out);
    }
    let model = opts.model.as_deref().unwrap_or(pricing::DEFAULT_MODEL);
    let usd_per_mtok = pricing::price(model, std::env::var(pricing::PRICE_ENV).ok().as_deref()).map_err(Error::InvalidArgs)?;
    if let Some(dir) = dir {
        // Best effort: the ledger reads the same whether or not this works.
        let _ = log::compact(dir, now);
    }
    let entries = dir.map(log::read_dir).unwrap_or_default();
    let offset: fn(i64) -> i64 = if opts.utc { |_| 0 } else { localtime::local_offset };
    let summary = Summary {
        version: 1,
        model: model.to_string(),
        usd_per_mtok,
        days: if opts.utc { "utc" } else { "local" },
        ledger: dir.map(|d| d.display().to_string()),
        buckets: summarize(&entries, now, &offset, usd_per_mtok, opts.verbose),
    };
    if opts.json {
        writeln!(out, "{}", serde_json::to_string_pretty(&summary)?)?;
    } else {
        write_text(out, &summary)?;
    }
    Ok(())
}

/// Delete every session file in `dir`.
fn reset(json: bool, dir: Option<&Path>, out: &mut dyn Write) -> crate::Result<()> {
    let dir = dir.ok_or_else(|| Error::InvalidArgs("no ledger directory: set NEX_CONTEXT_LEDGER_DIR".to_string()))?;
    let files = log::session_files(dir);
    // compacted.jsonl goes too, but it is not a session.
    let sessions = files.iter().filter(|f| f.file_name().is_some_and(|n| n != log::COMPACTED)).count();
    for file in &files {
        match std::fs::remove_file(file) {
            // Another reset (or cleanup) got there first: it is gone either way.
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    if json {
        let done = Reset { reset: true, ledger: dir.display().to_string(), sessions };
        writeln!(out, "{}", serde_json::to_string(&done)?)?;
    } else {
        writeln!(out, "savings: cleared {sessions} session(s) from {}", dir.display())?;
    }
    Ok(())
}

/// The text dashboard.
fn write_text(out: &mut dyn Write, summary: &Summary) -> std::io::Result<()> {
    writeln!(out, "nex-context savings: tokens not spent reading whole files")?;
    writeln!(out, "USD at {} input prices (${:.2} per 1M tokens); {} days", summary.model, summary.usd_per_mtok, summary.days)?;
    writeln!(out)?;
    for bucket in &summary.buckets {
        writeln!(out, "{:<12} {}", bucket.label, columns(&bucket.totals))?;
        for tool in bucket.tools.iter().flatten() {
            writeln!(out, "  {:<22} {}  ({} calls)", tool.tool, columns(&tool.totals), tool.totals.calls)?;
        }
    }
    if summary.ledger.is_none() {
        writeln!(out, "\nNo ledger directory is known (set NEX_CONTEXT_LEDGER_DIR).")?;
    } else if summary.buckets.last().is_some_and(|all| all.totals.calls == 0) {
        writeln!(out, "\nNo savings booked yet. A call is booked when a nex-context tool answers in place of reading whole files.")?;
    }
    Ok(())
}

/// The bar, percent, saved/total and USD of a line.
fn columns(totals: &Totals) -> String {
    format!(
        "{}  {:5.1}%   {} / {} tokens   ${:.2}",
        bar(totals.percent),
        totals.percent,
        thousands(totals.saved_tokens),
        thousands(totals.baseline_tokens),
        totals.usd_saved
    )
}

/// `percent` as 20 cells.
fn bar(percent: f64) -> String {
    const CELLS: usize = 20;
    let filled = ((percent / 5.0).round().max(0.0) as usize).min(CELLS);
    "█".repeat(filled) + &"░".repeat(CELLS - filled)
}

/// `n` with a comma between each group of three digits.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// 2026-06-10T00:00:00Z.
    const JUNE_10: i64 = 1_781_049_600;
    const HOUR: i64 = 3600;
    const DAY: i64 = 24 * HOUR;

    fn entry(ts: i64, tool: &str, returned: usize, baseline: usize) -> Entry {
        Entry { ts, session: "s".into(), tool: tool.into(), returned_tokens: returned, baseline_tokens: baseline, files: vec![], calls: 1 }
    }

    fn calls(buckets: &[Bucket]) -> Vec<usize> {
        buckets.iter().map(|b| b.totals.calls).collect()
    }

    /// Entries around the day boundaries of UTC-5 when it is 2026-06-09 22:00 there.
    fn around_midnight() -> Vec<Entry> {
        [
            JUNE_10 + 5 * HOUR - 60,           // local June 9 23:59
            JUNE_10 - DAY + 5 * HOUR,          // local June 9 00:00
            JUNE_10 - DAY + 5 * HOUR - 60,     // local June 8 23:59
            JUNE_10 - 7 * DAY + 5 * HOUR,      // local June 3 00:00
            JUNE_10 - 7 * DAY + 5 * HOUR - 60, // local June 2 23:59
            JUNE_10 - 525 * DAY,               // 2025-01-01
        ]
        .map(|ts| entry(ts, "t", 1, 10))
        .to_vec()
    }

    fn run_text(opts: &Options, dir: Option<&Path>) -> String {
        let mut out = Vec::new();
        run(opts, dir, JUNE_10 + HOUR, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    /// A ledger of two sessions with one call each, both today (UTC).
    fn ledger() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (session, e) in [("a", entry(JUNE_10, "outline", 1000, 3000)), ("b", entry(JUNE_10 + 1, "symbol", 500, 1000))] {
            log::append(&log::session_file(dir.path(), session), &e).unwrap();
        }
        dir
    }

    /// Whether the price comes from the table, not the environment.
    fn table_prices() -> bool {
        std::env::var_os(pricing::PRICE_ENV).is_none()
    }

    #[test]
    fn buckets_by_local_day() {
        let buckets = summarize(&around_midnight(), JUNE_10 + 3 * HOUR, &|_| -18_000, 4.0, false);
        assert_eq!(
            buckets.iter().map(|b| (b.key, b.label)).collect::<Vec<_>>(),
            [("today", "Today"), ("last_7_days", "Last 7 days"), ("all_time", "All time")]
        );
        assert_eq!(calls(&buckets), [2, 4, 6]);
    }

    #[test]
    fn buckets_by_utc_day() {
        // It is June 10 in UTC: only the first entry is today, and both June 3 ones are 7 back.
        let buckets = summarize(&around_midnight(), JUNE_10 + 3 * HOUR, &|_| 0, 4.0, false);
        assert_eq!(calls(&buckets), [1, 3, 6]);
    }

    #[test]
    fn totals_maths() {
        let entries = [entry(JUNE_10, "t", 500_000, 1_500_000), entry(JUNE_10, "t", 900, 100)];
        let all = summarize(&entries, JUNE_10, &|_| 0, 4.0, false).pop().unwrap().totals;
        assert_eq!((all.calls, all.returned_tokens, all.baseline_tokens, all.saved_tokens), (2, 500_900, 1_500_100, 999_200));
        assert_eq!(all.percent, 100.0 * 999_200.0 / 1_500_100.0);
        assert!((all.usd_saved - 3.9968).abs() < 1e-9);
        let none = summarize(&[], JUNE_10, &|_| 0, 4.0, false).pop().unwrap().totals;
        assert_eq!(none, Totals::default());
    }

    #[test]
    fn a_compacted_entry_counts_all_its_calls() {
        let compacted = Entry { calls: 3, ..entry(JUNE_10, "t", 1, 10) };
        let buckets = summarize(&[compacted], JUNE_10, &|_| 0, 4.0, true);
        assert_eq!(calls(&buckets), [3, 3, 3]);
        assert_eq!(buckets[0].tools.as_ref().unwrap()[0].totals.calls, 3);
    }

    #[test]
    fn verbose_breaks_down_by_tool() {
        let entries = [entry(JUNE_10, "zed", 0, 10), entry(JUNE_10, "big", 0, 30), entry(JUNE_10, "abc", 0, 10), entry(JUNE_10, "big", 0, 20)];
        let buckets = summarize(&entries, JUNE_10, &|_| 0, 4.0, true);
        let tools = buckets[0].tools.as_ref().unwrap();
        let got: Vec<_> = tools.iter().map(|t| (t.tool.as_str(), t.totals.calls, t.totals.saved_tokens, t.totals.percent)).collect();
        assert_eq!(got, [("big", 2, 50, 100.0), ("abc", 1, 10, 100.0), ("zed", 1, 10, 100.0)]);
        assert!(summarize(&entries, JUNE_10, &|_| 0, 4.0, false).iter().all(|b| b.tools.is_none()));
    }

    #[test]
    fn json_shape() {
        if !table_prices() {
            return;
        }
        let dir = ledger();
        let opts = Options { json: true, utc: true, ..Options::default() };
        let text = run_text(&opts, Some(dir.path()));
        assert!(text.ends_with("}\n"), "{text}");
        let bucket = |key: &str, label: &str| {
            json!({"key": key, "label": label, "calls": 2, "returned_tokens": 1500, "baseline_tokens": 4000,
                   "saved_tokens": 2500, "percent": 62.5, "usd_saved": 0.01})
        };
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({
                "version": 1,
                "model": "claude-opus-5-5",
                "usd_per_mtok": 4.0,
                "days": "utc",
                "ledger": dir.path().display().to_string(),
                "buckets": [bucket("today", "Today"), bucket("last_7_days", "Last 7 days"), bucket("all_time", "All time")],
            })
        );

        let text = run_text(&Options { verbose: true, ..opts.clone() }, Some(dir.path()));
        let v: Value = serde_json::from_str(&text).unwrap();
        for i in 0..3 {
            assert_eq!(v["buckets"][i]["tools"][0]["tool"], "outline");
            assert_eq!(v["buckets"][i]["tools"][0]["saved_tokens"], 2000);
            assert_eq!(v["buckets"][i]["tools"][1]["tool"], "symbol");
        }

        let v: Value = serde_json::from_str(&run_text(&opts, None)).unwrap();
        assert_eq!(v["ledger"], Value::Null);
    }

    #[test]
    fn text_dashboard() {
        if !table_prices() {
            return;
        }
        let dir = ledger();
        let opts = Options { utc: true, ..Options::default() };
        let text = run_text(&opts, Some(dir.path()));
        // 62.5% is 12.5 cells, which rounds up to 13.
        let line = format!("{}{}   62.5%   2,500 / 4,000 tokens   $0.01", "█".repeat(13), "░".repeat(7));
        assert_eq!(
            text,
            format!(
                "nex-context savings: tokens not spent reading whole files\n\
                 USD at claude-opus-5-5 input prices ($4.00 per 1M tokens); utc days\n\n\
                 Today        {line}\nLast 7 days  {line}\nAll time     {line}\n"
            )
        );

        let verbose = run_text(&Options { verbose: true, ..opts.clone() }, Some(dir.path()));
        let tool = verbose.lines().find(|l| l.starts_with("  outline")).unwrap();
        assert!(tool.starts_with(&format!("  {:<22} █", "outline")), "{tool}");
        assert!(tool.ends_with("2,000 / 3,000 tokens   $0.01  (1 calls)"), "{tool}");

        let empty = tempfile::tempdir().unwrap();
        let text = run_text(&Options::default(), Some(empty.path()));
        assert!(text.contains("local days") && text.contains("No savings booked yet"), "{text}");
        let text = run_text(&Options::default(), None);
        assert!(text.contains("No ledger directory") && !text.contains("No savings booked yet"), "{text}");
    }

    #[test]
    fn reset_deletes_the_ledger() {
        let reset = Options { reset: true, ..Options::default() };
        let dir = ledger();
        // The compacted file is cleared too, but it is not a session.
        log::append(&dir.path().join(log::COMPACTED), &entry(JUNE_10 - 30 * DAY, "outline", 1, 2)).unwrap();
        let text = run_text(&reset, Some(dir.path()));
        assert_eq!(text, format!("savings: cleared 2 session(s) from {}\n", dir.path().display()));
        assert!(log::session_files(dir.path()).is_empty());

        let dir = ledger();
        let text = run_text(&Options { json: true, ..reset.clone() }, Some(dir.path()));
        assert_eq!(text.lines().count(), 1);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v, json!({"reset": true, "ledger": dir.path().display().to_string(), "sessions": 2}));
        assert!(log::session_files(dir.path()).is_empty());

        let result = run(&reset, None, JUNE_10, &mut Vec::new());
        assert!(matches!(result, Err(Error::InvalidArgs(_))), "{result:?}");
    }

    #[test]
    fn unknown_model_is_an_error() {
        if !table_prices() {
            return;
        }
        let opts = Options { model: Some("gpt-x".into()), ..Options::default() };
        let result = run(&opts, None, JUNE_10, &mut Vec::new());
        assert!(matches!(result, Err(Error::InvalidArgs(_))), "{result:?}");
    }

    #[test]
    fn thousands_separators() {
        for (n, text) in [(0, "0"), (999, "999"), (1000, "1,000"), (1_234_567, "1,234,567")] {
            assert_eq!(thousands(n), text);
        }
    }

    #[test]
    fn bar_is_clamped() {
        assert_eq!(bar(0.0), "░".repeat(20));
        assert_eq!(bar(250.0), "█".repeat(20));
    }
}
