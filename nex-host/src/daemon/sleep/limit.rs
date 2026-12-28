//! Continuing agents that were put to sleep stopped by a usage limit, once it resets: each is
//! woken shortly after and told, once, to continue.
//!
//! Claude Code has a timer of its own that continues a limited conversation, usually within
//! two minutes of the reset, while its process is alive. So one that was awake through it is
//! left to that ([`to_continue`]), and for the rest the transcript is read again just before
//! anything is typed. Whichever comes first, the other then finds the conversation has moved
//! on. The message is only ever typed at once, never left waiting: by the time it could be
//! typed in, what the transcript said may not hold any more.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nex_host::awake::millis;
use nex_host::clis::UsageLimit;
use nex_host::proto::Status;

use super::rouse;
use crate::daemon::agent::{Agent, Held};
use crate::daemon::log;
use crate::daemon::mail;
use crate::daemon::state::State;
use crate::util::now_ms;

/// How long after its limit resets an agent is woken.
const AFTER_RESET: Duration = Duration::from_secs(30);
/// How long after that Claude Code gets to continue by itself in an agent that is awake.
const OWN_TIMER: Duration = Duration::from_secs(3 * 60);
/// How long between two wakes: several agents usually share one reset.
const APART: Duration = Duration::from_secs(5);
/// How long ago something must have been typed in before the transcript is trusted: it isn't
/// there at once.
const TYPED_MS: u64 = 3000;
/// How long one the daemon woke gets to be ready for its message. It doesn't sleep meanwhile.
const GIVE_UP: Duration = Duration::from_secs(30 * 60);
/// What an agent is told.
const CONTINUE: &str =
    "Your usage limit has reset. Continue the task you were working on when the limit was reached; do not repeat work that is already complete.";

/// Whether an agent going to sleep at `now` stopped by `limit` is to be continued after it.
/// Not when:
/// - the limit had reset by the time the agent was started (at `started`): it was started on an
///   old conversation, to look at or to do something else. With the reset still ahead, it may
///   be a limited agent whose pane was restored;
/// - it has been awake long enough since the reset for Claude Code to have continued it. The
///   computer being suspended (`suspended`, in ms, between two times) isn't being awake, and
///   one the daemon was waiting to continue already (`held`) still is.
///
/// All times are unix ms.
pub(super) fn to_continue(limit: UsageLimit, started: u64, held: bool, now: u64, suspended: impl Fn(u64, u64) -> u64) -> bool {
    let Some(reset) = limit.resets_at else { return false };
    let awake_since = || now.saturating_sub(reset).saturating_sub(suspended(reset, now));
    reset > started && (now <= reset || held || awake_since() < millis(AFTER_RESET + OWN_TIMER))
}

/// Continues agents that were put to sleep stopped by a usage limit, once it resets.
pub struct Continuer {
    /// Wake this long after the reset.
    pub(super) after_reset: Duration,
    /// For one awake then, how long Claude Code gets to continue it by itself.
    pub(super) own_timer: Duration,
    /// Between two wakes.
    pub(super) apart: Duration,
    /// How long one that was woken gets to be ready.
    pub(super) give_up: Duration,
    last_wake: Option<Instant>,
}

impl Default for Continuer {
    fn default() -> Self {
        Continuer { after_reset: AFTER_RESET, own_timer: OWN_TIMER, apart: APART, give_up: GIVE_UP, last_wake: None }
    }
}

impl Continuer {
    /// Wake or tell the agents whose limit has reset. Runs on the daemon's idle tick, and
    /// costs nothing for an agent that isn't held.
    pub fn check(&mut self, state: &Arc<State>) {
        let mut held: Vec<(Arc<Agent>, Held)> =
            state.agents_where(|a| a.held().is_some()).into_iter().filter_map(|a| a.held().map(|h| (a, h))).collect();
        // A steady order: the earliest reset first.
        held.sort_by_key(|(a, h)| (h.resets_at, a.started));
        for (a, held) in held {
            self.check_one(state, &a, held);
        }
    }

    fn check_one(&mut self, state: &Arc<State>, a: &Arc<Agent>, held: Held) {
        if a.exited() {
            return a.set_held(None);
        }
        // Wall-clock time, so a reset that passed while the computer was suspended is seen.
        let now = now_ms();
        if now < self.due(held.resets_at) {
            // A clock that was ahead has been set back.
            if held.passed.is_some() {
                a.set_held(Some(Held { passed: None, ..held }));
            }
            return;
        }
        if held.woken.is_some_and(|at| at.elapsed() >= self.give_up) {
            log(&format!("{} ({}) was woken to continue, but was never ready to be told: leaving it", a.name, a.id));
            return a.set_held(None);
        }
        if a.resting() {
            if held.woken.is_some() {
                // Nothing happens if a wake is under way.
                return rouse(a);
            }
            if self.last_wake.is_some_and(|at| at.elapsed() < self.apart) {
                return;
            }
            // The conversation may have been carried on elsewhere.
            if self.current(a, &held, now).is_some() {
                let woken = Some(Instant::now());
                a.set_held(Some(Held { woken, ..held }));
                self.last_wake = woken;
                log(&format!("{} ({}): its usage limit has reset, waking it to continue", a.name, a.id));
                rouse(a);
            }
            return;
        }
        if held.woken.is_none() {
            let passed = held.passed.unwrap_or_else(Instant::now);
            if held.passed.is_none() {
                a.set_held(Some(Held { passed: Some(passed), ..held.clone() }));
            }
            if passed.elapsed() < self.own_timer {
                return;
            }
        }
        if !ready(a) {
            return;
        }
        let Some(limit) = self.current(a, &held, now) else { return };
        // Anything it has drawn while the transcript was read may be Claude Code continuing by
        // itself: then, or if it can't be typed in for another reason, look again next tick.
        if ready(a) && mail::type_now(state, a, CONTINUE) {
            a.continued(limit);
        }
    }

    /// When an agent whose limit resets at `resets_at` is to be seen to (unix ms).
    fn due(&self, resets_at: u64) -> u64 {
        resets_at.saturating_add(millis(self.after_reset))
    }

    /// The limit `a` is still to be continued after, its reset past, as its transcript has it
    /// now. Otherwise what's held is dropped, or moved to the new reset if it hit one again.
    fn current(&self, a: &Agent, held: &Held, now: u64) -> Option<UsageLimit> {
        if a.session(now).claude.and_then(|c| c.session_id).is_some_and(|id| a.strayed(&id)) {
            return None;
        }
        let limit = a.look_at_limit(&held.session_id).filter(|l| !a.was_continued(*l));
        let Some((limit, resets_at)) = limit.and_then(|l| Some((l, l.resets_at?))) else {
            a.set_held(None);
            return None;
        };
        if now < self.due(resets_at) {
            a.set_held(Some(Held { session_id: held.session_id.clone(), resets_at, woken: None, passed: None }));
            return None;
        }
        Some(limit)
    }
}

/// Whether `a` can be typed to right now, at its prompt with nothing just typed in.
fn ready(a: &Agent) -> bool {
    let now = now_ms();
    let quiet = |at: u64| now.saturating_sub(at) >= TYPED_MS;
    let s = a.session(now);
    // Which conversation it's in must be known, to tell it's the one to continue.
    mail::can_take(a)
        && s.status == Status::Idle
        && s.claude.is_some_and(|c| c.session_id.is_some())
        && quiet(a.last_input.load(Ordering::Relaxed))
        && quiet(a.last_message.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::testing::{kill_all, start_kind, state};

    const MINUTE: u64 = 60_000;
    const NOW: u64 = 1_000 * MINUTE;

    #[test]
    fn who_is_to_be_continued() {
        let limit = |at: u64, reset: u64| UsageLimit { at, resets_at: Some(reset) };
        let awake = |_, _| 0;
        let started = NOW - 500 * MINUTE;
        assert!(to_continue(limit(NOW - 10 * MINUTE, NOW + 60 * MINUTE), started, false, NOW, awake), "still limited");
        assert!(to_continue(limit(NOW - 10 * MINUTE, NOW - MINUTE), started, false, NOW, awake), "Claude Code hadn't had its chance");
        assert!(!to_continue(limit(NOW - 60 * MINUTE, NOW - 5 * MINUTE), started, false, NOW, awake), "it had");
        assert!(to_continue(limit(NOW - 60 * MINUTE, NOW - 5 * MINUTE), started, true, NOW, awake), "the daemon was at it");
        // The reset passed during a suspend that ended a minute ago.
        let suspended = |from: u64, to: u64| (to - from).saturating_sub(MINUTE);
        assert!(to_continue(limit(NOW - 400 * MINUTE, NOW - 300 * MINUTE), started, false, NOW, suspended));
        // Limits from before it was started: only one that had reset by then is ignored.
        let before = |reset| to_continue(limit(started - 60 * MINUTE, reset), started, false, NOW, suspended);
        assert!(!before(started - MINUTE));
        assert!(!before(started));
        assert!(before(NOW + 60 * MINUTE), "restored while limited");
        assert!(!to_continue(UsageLimit { at: NOW, resets_at: None }, started, false, NOW, awake));
    }

    #[test]
    fn one_whose_reset_is_ahead_is_left_alone() {
        let state = state();
        let a = start_kind(&state, "a1", "dev", &["sleep", "30"], None, "claude");
        let resets_at = now_ms() + 60_000;
        a.set_held(Some(Held { session_id: "0b9c5d1e".into(), resets_at, woken: None, passed: None }));
        Continuer::default().check(&state);
        let h = a.held().expect("still held");
        assert_eq!((h.resets_at, h.woken, h.passed), (resets_at, None, None));
        kill_all(&state);
    }

    #[test]
    fn one_that_is_never_ready_is_given_up() {
        let state = state();
        // It never names its conversation.
        let a = start_kind(&state, "a1", "dev", &["sleep", "30"], None, "claude");
        let resets_at = now_ms() - 60_000;
        a.set_held(Some(Held { session_id: "0b9c5d1e".into(), resets_at, woken: Some(Instant::now()), passed: None }));
        let mut c = Continuer::default();
        c.check(&state);
        assert!(a.held().is_some(), "it has time left");
        c.give_up = Duration::ZERO;
        c.check(&state);
        assert_eq!(a.held(), None);
        kill_all(&state);
    }
}
