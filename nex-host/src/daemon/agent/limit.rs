//! The usage limits an agent has been stopped by, as far as the daemon has noticed: which one
//! it is on now, the times it has spent on one (for pipelines, see `Session::limited`), and,
//! for one put to sleep on a limit, the reset it's to be continued at (see
//! `daemon/sleep/limit.rs`).
//!
//! A limit is noticed by reading the end of the conversation's transcript
//! ([`Agent::look_at_limit`]): when the agent goes to sleep, when it has sat idle on a task for
//! long enough to be reminded of it, and just before it's told to continue; never on every tick.

use std::time::{Duration, Instant};

use nex_host::clis::{self, UsageLimit};
use nex_host::proto::LimitedSpan;

use crate::daemon::agent::Agent;
use crate::util::Locked;

/// How long after its reset a limit still counts as what an agent is stopped by: Claude Code
/// carries on by itself within two minutes, and the daemon wakes sleeping agents one by one.
/// One still idle after that is stopped by something else.
pub const RESET_GRACE: Duration = Duration::from_secs(5 * 60);
/// How many of its last limits an agent's session tells of.
const SPANS_KEPT: usize = 32;

/// See the module docs.
#[derive(Default)]
pub struct Limits {
    /// The limit it was last seen stopped by, and since when it has been working again.
    latest: Option<(UsageLimit, Option<u64>)>,
    /// The times spent on the ones before that, oldest first.
    past: Vec<LimitedSpan>,
    held: Option<Held>,
    /// When it stopped (`UsageLimit::at`) on the limit it was last told to continue after:
    /// it's told once.
    continued: Option<u64>,
}

/// An agent put to sleep while stopped by a limit: it's to be continued once that resets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The conversation to continue.
    pub session_id: String,
    /// When its limit resets (unix ms).
    pub resets_at: u64,
    /// The daemon has woken it to continue it: it gets its message once it can take it.
    pub woken: bool,
    /// When the daemon first saw the reset had passed with it awake (woken by someone else).
    pub passed: Option<Instant>,
}

/// The time spent on `limit`, for one working again since `end`. While it's stopped, `None`
/// as its end; a reset long past ends it regardless. `None`: a limit that doesn't say when it
/// resets, which nothing should wait for.
fn span(limit: UsageLimit, end: Option<u64>, now: u64) -> Option<LimitedSpan> {
    let last = limit.resets_at?.saturating_add(RESET_GRACE.as_millis() as u64);
    let to = match end {
        Some(end) => Some(end.min(last)),
        None => (now >= last).then_some(last),
    };
    Some(LimitedSpan { from: limit.at, to: to.map(|t| t.max(limit.at)) })
}

impl Limits {
    /// Its transcript was read at `now`: its latest turn ended on `limit`, or on none.
    pub fn saw(&mut self, limit: Option<UsageLimit>, now: u64) {
        let Some(limit) = limit else { return self.carried_on(now) };
        if let Some((before, end)) = self.latest
            && before.at != limit.at
        {
            // Stopped again: the one before lasted until this one at most.
            self.past.extend(span(before, Some(end.unwrap_or(limit.at)), now));
            let extra = self.past.len().saturating_sub(SPANS_KEPT - 1);
            self.past.drain(..extra);
        }
        // The same one again: it only looked like it was working (a pane woke it).
        self.latest = Some((limit, None));
    }

    /// It's working at `now`, so it isn't stopped by a limit any more.
    pub fn carried_on(&mut self, now: u64) {
        if let Some((_, end @ None)) = &mut self.latest {
            *end = Some(now);
        }
    }

    /// Whether it's stopped by a limit at `now`, as last seen.
    pub fn stopped(&self, now: u64) -> bool {
        self.latest.is_some_and(|(limit, end)| end.is_none() && span(limit, None, now).is_none_or(|s| s.to.is_none()))
    }

    /// The times it was stopped by a limit, oldest first.
    pub fn spans(&self, now: u64) -> Vec<LimitedSpan> {
        let latest = self.latest.and_then(|(limit, end)| span(limit, end, now));
        self.past.iter().copied().chain(latest).collect()
    }

    /// It went to sleep with conversation `session_id` stopped by `limit` (or none): what it's
    /// to be continued at, if anything.
    pub fn hold(&mut self, session_id: Option<&str>, limit: Option<UsageLimit>) {
        self.held = session_id
            .zip(limit)
            .filter(|(_, limit)| self.continued != Some(limit.at))
            .and_then(|(id, limit)| Some(Held { session_id: id.into(), resets_at: limit.resets_at?, woken: false, passed: None }));
    }
}

impl Agent {
    /// The usage limit its conversation `session_id` is stopped on at `now`, if its latest turn
    /// ended on one. Reads the end of its transcript, and remembers what that said.
    pub fn look_at_limit(&self, session_id: &str, now: u64) -> Option<UsageLimit> {
        let cli = clis::by_kind(&self.kind)?;
        let home = self.cli_home.clone().or_else(|| cli.home())?;
        let limit = cli.usage_limit(&home, &self.cwd, session_id);
        self.limits.locked().saw(limit, now);
        limit
    }

    /// See [`Limits::carried_on`].
    pub fn carried_on(&self, now: u64) {
        self.limits.locked().carried_on(now);
    }

    /// See [`Limits::stopped`].
    pub fn stopped_by_limit(&self, now: u64) -> bool {
        self.limits.locked().stopped(now)
    }

    /// See [`Limits::spans`].
    pub fn limited(&self, now: u64) -> Vec<LimitedSpan> {
        self.limits.locked().spans(now)
    }

    /// See [`Limits::hold`].
    pub fn hold(&self, session_id: Option<&str>, limit: Option<UsageLimit>) {
        self.limits.locked().hold(session_id, limit);
    }

    /// What it's to be continued at, if it went to sleep on a limit.
    pub fn held(&self) -> Option<Held> {
        self.limits.locked().held.clone()
    }

    /// Replace what [`Agent::held`] says (`None`: it isn't to be continued any more).
    pub fn set_held(&self, held: Option<Held>) {
        self.limits.locked().held = held;
    }

    /// It's being told to continue after `limit`: never again for the same one.
    pub fn continued(&self, limit: UsageLimit) {
        let mut limits = self.limits.locked();
        limits.held = None;
        limits.continued = Some(limit.at);
    }

    /// Whether it was told to continue after `limit` already.
    pub fn was_continued(&self, limit: UsageLimit) -> bool {
        self.limits.locked().continued == Some(limit.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRACE: u64 = RESET_GRACE.as_millis() as u64;

    fn limit(at: u64, resets_at: u64) -> UsageLimit {
        UsageLimit { at, resets_at: Some(resets_at) }
    }

    fn spans(l: &Limits, now: u64) -> Vec<(u64, Option<u64>)> {
        l.spans(now).iter().map(|s| (s.from, s.to)).collect()
    }

    #[test]
    fn carrying_on_closes_the_span() {
        let mut l = Limits::default();
        l.saw(Some(limit(100, 10_000)), 100);
        assert!(l.stopped(200));
        assert_eq!(spans(&l, 200), [(100, None)]);
        l.carried_on(300);
        assert!(!l.stopped(400));
        assert_eq!(spans(&l, 400), [(100, Some(300))]);
    }

    #[test]
    fn the_same_limit_seen_again_is_one_span() {
        let mut l = Limits::default();
        l.saw(Some(limit(100, 10_000)), 100);
        l.carried_on(300);
        l.saw(Some(limit(100, 10_000)), 400);
        assert!(l.stopped(400));
        assert_eq!(spans(&l, 400), [(100, None)]);
    }

    #[test]
    fn a_new_limit_closes_the_one_before() {
        let mut l = Limits::default();
        l.saw(Some(limit(100, 10_000)), 100);
        l.saw(Some(limit(500, 20_000)), 500);
        assert_eq!(spans(&l, 600), [(100, Some(500)), (500, None)]);
        l.carried_on(700);
        l.saw(Some(limit(900, 30_000)), 900);
        assert_eq!(spans(&l, 900), [(100, Some(500)), (500, Some(700)), (900, None)]);
    }

    #[test]
    fn long_past_its_reset_it_is_not_stopped() {
        let mut l = Limits::default();
        l.saw(Some(limit(100, 1000)), 100);
        assert!(l.stopped(1000 + GRACE - 1));
        assert!(!l.stopped(1000 + GRACE));
        assert_eq!(spans(&l, 1000 + GRACE + 5), [(100, Some(1000 + GRACE))]);
    }

    #[test]
    fn with_no_reset_it_is_stopped_with_no_span() {
        let mut l = Limits::default();
        l.saw(Some(UsageLimit { at: 100, resets_at: None }), 100);
        assert!(l.stopped(u64::MAX));
        assert!(l.spans(200).is_empty());
    }

    #[test]
    fn only_the_last_spans_are_kept() {
        let mut l = Limits::default();
        let n = SPANS_KEPT as u64 + 5;
        for i in 1..=n {
            l.saw(Some(limit(i * 10, 1_000_000)), i * 10);
        }
        let kept = spans(&l, n * 10);
        assert_eq!(kept.len(), SPANS_KEPT);
        assert_eq!(kept.last(), Some(&(n * 10, None)));
    }

    #[test]
    fn what_is_held() {
        let mut l = Limits::default();
        let held = |l: &Limits| l.held.as_ref().map(|h| (h.session_id.clone(), h.resets_at, h.woken, h.passed));
        l.hold(Some("s"), Some(limit(100, 1000)));
        assert_eq!(held(&l), Some(("s".into(), 1000, false, None)));
        for (id, lim) in [(Some("s"), None), (None, Some(limit(100, 1000))), (Some("s"), Some(UsageLimit { at: 100, resets_at: None }))] {
            l.hold(Some("s"), Some(limit(100, 1000)));
            l.hold(id, lim);
            assert_eq!(held(&l), None);
        }
        l.continued = Some(100);
        l.hold(Some("s"), Some(limit(100, 1000)));
        assert_eq!(held(&l), None, "told to continue after it already");
    }
}
