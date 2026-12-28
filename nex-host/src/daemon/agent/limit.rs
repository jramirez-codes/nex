//! The usage limits an agent has been stopped by, as far as the daemon has noticed: which one
//! it is on now, the times it has spent on one (for pipelines, see `Session::limited`), and,
//! for one put to sleep on a limit, the reset it's to be continued at (see
//! `daemon/sleep/limit.rs`).
//!
//! A limit is noticed by reading the end of the conversation's transcript
//! ([`Agent::look_at_limit`]): when the agent goes to sleep, when it has sat idle on a task for
//! long enough to be reminded of it, and just before it's told to continue; never on every tick.

use std::time::{Duration, Instant};

use nex_host::awake::Moment;
use nex_host::clis::{self, UsageLimit};
use nex_host::proto::LimitedSpan;

use crate::daemon::agent::Agent;
use crate::daemon::log;
use crate::util::Locked;

/// How long after the daemon first sees that its limit has reset an agent still counts as
/// stopped by it, in time awake: Claude Code carries on by itself, usually within two minutes
/// though it has taken eight, and the daemon wakes sleeping agents one by one. One still idle
/// after that is stopped by something else.
pub const RESET_GRACE: Duration = Duration::from_secs(10 * 60);
/// How many of its last limits an agent's session tells of.
const SPANS_KEPT: usize = 32;

/// See the module docs.
#[derive(Default)]
pub struct Limits {
    /// The limit it was last seen stopped by.
    latest: Option<Stop>,
    /// The times spent on the ones before that, oldest first.
    past: Vec<LimitedSpan>,
    held: Option<Held>,
    /// The conversation it was last found in instead of the one it was held for. It may be
    /// another agent's, so it's never held for that one.
    strayed: Option<String>,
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
    /// When the daemon woke it to continue it: it gets its message once it can take it.
    pub woken: Option<Instant>,
    /// When the daemon first saw the reset had passed with it awake (woken by someone else).
    pub passed: Option<Instant>,
}

/// A limit an agent stopped on, and what has happened since.
struct Stop {
    limit: UsageLimit,
    /// Since when it has been working again (unix ms).
    end: Option<u64>,
    /// When the daemon first saw that the limit had reset.
    reset_seen: Option<Instant>,
    /// When [`RESET_GRACE`] had gone by since (unix ms).
    over: Option<u64>,
}

impl Stop {
    fn new(limit: UsageLimit) -> Stop {
        Stop { limit, end: None, reset_seen: None, over: None }
    }

    /// Note at `now` whether it has reset, and whether that was long enough ago.
    fn look(&mut self, now: Moment) {
        if self.limit.resets_at.is_none_or(|at| now.wall < at) {
            // What a clock that was ahead, and has been set back, made of it doesn't count.
            (self.reset_seen, self.over) = (None, None);
            return;
        }
        let seen = *self.reset_seen.get_or_insert(now.awake);
        if self.over.is_none() && now.awake.saturating_duration_since(seen) >= RESET_GRACE {
            self.over = Some(now.wall);
        }
    }

    /// When it stopped mattering; `None` while the agent is still stopped by it.
    fn to(&self) -> Option<u64> {
        [self.end, self.over].into_iter().flatten().min().map(|to| to.max(self.limit.at))
    }

    /// The time spent on it. `None`: a limit that doesn't say when it resets, which nothing
    /// should wait for.
    fn span(&self) -> Option<LimitedSpan> {
        self.limit.resets_at.map(|_| LimitedSpan { from: self.limit.at, to: self.to() })
    }
}

impl Limits {
    /// Its transcript was read at `now`: its latest turn ended on `limit`, or on none.
    pub fn saw(&mut self, limit: Option<UsageLimit>, now: Moment) {
        let Some(limit) = limit else { return self.carried_on(now) };
        match &mut self.latest {
            // The same one again: it only looked like it was working (a pane woke it).
            Some(stop) if stop.limit.at == limit.at => stop.end = None,
            latest => {
                if let Some(mut before) = latest.replace(Stop::new(limit)) {
                    // Stopped again: the one before lasted until this one at most.
                    before.end.get_or_insert(limit.at);
                    self.past.extend(before.span());
                    let extra = self.past.len().saturating_sub(SPANS_KEPT - 1);
                    self.past.drain(..extra);
                }
            }
        }
    }

    /// It's working at `now`, so it isn't stopped by a limit any more.
    pub fn carried_on(&mut self, now: Moment) {
        if let Some(stop) = &mut self.latest {
            stop.look(now);
            stop.end.get_or_insert(now.wall);
        }
    }

    /// Whether it's stopped by a limit at `now`, as last seen.
    pub fn stopped(&mut self, now: Moment) -> bool {
        self.latest.as_mut().is_some_and(|stop| {
            stop.look(now);
            stop.to().is_none()
        })
    }

    /// The times it was stopped by a limit, oldest first.
    pub fn spans(&mut self, now: Moment) -> Vec<LimitedSpan> {
        let latest = self.latest.as_mut().and_then(|stop| {
            stop.look(now);
            stop.span()
        });
        self.past.iter().copied().chain(latest).collect()
    }

    /// It went to sleep with conversation `session_id` stopped by `limit` (or none it's to be
    /// continued after): what it's to be continued at, if anything.
    pub fn hold(&mut self, session_id: Option<&str>, limit: Option<UsageLimit>) {
        self.held = session_id
            .zip(limit)
            .filter(|(id, limit)| self.continued != Some(limit.at) && self.strayed.as_deref() != Some(*id))
            .and_then(|(id, limit)| Some(Held { session_id: id.into(), resets_at: limit.resets_at?, woken: None, passed: None }));
    }

    /// It's in conversation `session_id`. If it was held for another one it isn't any more:
    /// what it was held for.
    pub fn stray(&mut self, session_id: &str) -> Option<Held> {
        let held = self.held.take_if(|h| h.session_id != session_id)?;
        self.strayed = Some(session_id.into());
        Some(held)
    }
}

impl Agent {
    /// The usage limit its conversation `session_id` is stopped on, if its latest turn ended
    /// on one. Reads the end of its transcript, and remembers what that said: if it has moved
    /// on, or is in another conversation than it was held for, it isn't held any more.
    pub fn look_at_limit(&self, session_id: &str) -> Option<UsageLimit> {
        let cli = clis::by_kind(&self.kind)?;
        let home = self.cli_home.clone().or_else(|| cli.home())?;
        let limit = cli.usage_limit(&home, &self.cwd, session_id);
        self.strayed(session_id);
        let mut limits = self.limits.locked();
        limits.saw(limit, Moment::now());
        if limit.is_none() {
            limits.held = None;
        }
        limit
    }

    /// Whether it was held for another conversation than `session_id`, the one it's in: it
    /// isn't any more. Waking falls back to the folder's latest conversation when its own
    /// can't be resumed, and whoever attached may have gone to another one.
    pub fn strayed(&self, session_id: &str) -> bool {
        let held = self.limits.locked().stray(session_id);
        if let Some(held) = &held {
            log(&format!("{} ({}) is in conversation {session_id} now, not {}: not continuing it", self.name, self.id, held.session_id));
        }
        held.is_some()
    }

    /// See [`Limits::carried_on`].
    pub fn carried_on(&self) {
        self.limits.locked().carried_on(Moment::now());
    }

    /// See [`Limits::stopped`].
    pub fn stopped_by_limit(&self) -> bool {
        self.limits.locked().stopped(Moment::now())
    }

    /// See [`Limits::spans`].
    pub fn limited(&self) -> Vec<LimitedSpan> {
        self.limits.locked().spans(Moment::now())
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

    /// It has been told to continue after `limit`: never again for the same one.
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

    const S: Duration = Duration::from_secs(1);
    /// The wall clock at [`start`].
    const WALL: u64 = 1_000_000;

    fn start() -> Moment {
        Moment { awake: Instant::now(), wall: WALL }
    }

    /// A limit hit `at` seconds after the start that resets at `resets`.
    fn limit(at: u64, resets: u64) -> UsageLimit {
        UsageLimit { at: WALL + at * 1000, resets_at: Some(WALL + resets * 1000) }
    }

    /// The spans at `now`, in seconds after the start.
    fn spans(l: &mut Limits, now: Moment) -> Vec<(u64, Option<u64>)> {
        l.spans(now).iter().map(|s| ((s.from - WALL) / 1000, s.to.map(|t| (t - WALL) / 1000))).collect()
    }

    #[test]
    fn carrying_on_closes_the_span() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 1000)), t + S);
        assert!(l.stopped(t + 2 * S));
        assert_eq!(spans(&mut l, t + 2 * S), [(1, None)]);
        l.carried_on(t + 3 * S);
        assert!(!l.stopped(t + 4 * S));
        assert_eq!(spans(&mut l, t + 4 * S), [(1, Some(3))]);
    }

    #[test]
    fn the_same_limit_seen_again_is_one_span() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 1000)), t + S);
        l.carried_on(t + 3 * S);
        l.saw(Some(limit(1, 1000)), t + 4 * S);
        assert!(l.stopped(t + 4 * S));
        assert_eq!(spans(&mut l, t + 4 * S), [(1, None)]);
    }

    #[test]
    fn a_new_limit_closes_the_one_before() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 1000)), t + S);
        l.saw(Some(limit(5, 2000)), t + 5 * S);
        assert_eq!(spans(&mut l, t + 6 * S), [(1, Some(5)), (5, None)]);
        l.carried_on(t + 7 * S);
        l.saw(Some(limit(9, 3000)), t + 9 * S);
        assert_eq!(spans(&mut l, t + 9 * S), [(1, Some(5)), (5, Some(7)), (9, None)]);
    }

    #[test]
    fn long_after_its_reset_it_is_not_stopped() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 100)), t + S);
        let reset = t + 100 * S;
        assert!(l.stopped(reset));
        assert!(l.stopped(reset + (RESET_GRACE - S)));
        let over = reset + RESET_GRACE;
        assert!(!l.stopped(over));
        let to = 100 + RESET_GRACE.as_secs();
        assert_eq!(spans(&mut l, over + 60 * S), [(1, Some(to))]);
        // Seeing the same one again doesn't start it over.
        l.saw(Some(limit(1, 100)), over + 60 * S);
        assert!(!l.stopped(over + 60 * S));
    }

    #[test]
    fn a_reset_that_passed_while_suspended_gets_its_grace_after() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 100)), t + S);
        assert!(l.stopped(t + 2 * S));
        // Back ten hours later: Claude Code hasn't had its chance yet.
        let back = Moment { wall: WALL + 36_000_000, ..t + 3 * S };
        assert!(l.stopped(back));
        assert!(l.stopped(back + (RESET_GRACE - S)));
        assert!(!l.stopped(back + RESET_GRACE), "it does end");
    }

    #[test]
    fn with_no_reset_it_is_stopped_with_no_span() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(UsageLimit { at: WALL, resets_at: None }), t);
        assert!(l.stopped(t + 1_000_000 * S));
        assert!(l.spans(t + S).is_empty());
    }

    #[test]
    fn only_the_last_spans_are_kept() {
        let (mut l, t) = (Limits::default(), start());
        let n = u32::try_from(SPANS_KEPT).unwrap() + 5;
        for i in 1..=n {
            l.saw(Some(limit(i.into(), 100_000)), t + i * S);
        }
        let kept = spans(&mut l, t + n * S);
        assert_eq!(kept.len(), SPANS_KEPT);
        assert_eq!(kept.last(), Some(&(n.into(), None)));
    }

    #[test]
    fn what_is_held() {
        let mut l = Limits::default();
        let held = |l: &Limits| l.held.as_ref().map(|h| (h.session_id.clone(), h.resets_at, h.woken, h.passed));
        l.hold(Some("s"), Some(limit(1, 10)));
        assert_eq!(held(&l), Some(("s".into(), WALL + 10_000, None, None)));
        for (id, lim) in [(Some("s"), None), (None, Some(limit(1, 10))), (Some("s"), Some(UsageLimit { at: 100, resets_at: None }))] {
            l.hold(Some("s"), Some(limit(1, 10)));
            l.hold(id, lim);
            assert_eq!(held(&l), None);
        }
        l.continued = Some(limit(1, 10).at);
        l.hold(Some("s"), Some(limit(1, 10)));
        assert_eq!(held(&l), None, "told to continue after it already");
    }

    #[test]
    fn it_is_never_held_for_a_conversation_it_strayed_to() {
        let mut l = Limits::default();
        assert!(l.stray("own").is_none(), "held for nothing");
        l.hold(Some("own"), Some(limit(1, 10)));
        assert!(l.stray("own").is_none());
        assert_eq!(l.stray("other").map(|h| h.session_id).as_deref(), Some("own"));
        for _ in 0..2 {
            l.hold(Some("other"), Some(limit(2, 10)));
            assert_eq!(l.held, None);
        }
        l.hold(Some("own"), Some(limit(1, 10)));
        assert!(l.held.is_some(), "back in its own");
    }

    #[test]
    fn a_clock_set_back_before_the_reset_starts_the_grace_over() {
        let (mut l, t) = (Limits::default(), start());
        l.saw(Some(limit(1, 1000)), t + S);
        let wrong = Moment { wall: WALL + 5_000_000, ..t + 2 * S };
        assert!(l.stopped(wrong));
        assert!(!l.stopped(wrong + RESET_GRACE));
        // Put right, with the reset still ahead.
        assert!(l.stopped(t + 700 * S));
        let reset = t + 1000 * S;
        assert!(l.stopped(reset));
        assert!(l.stopped(reset + (RESET_GRACE - S)));
        assert!(!l.stopped(reset + RESET_GRACE));
    }
}
