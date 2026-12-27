//! Continuing agents that were put to sleep stopped by a usage limit, once it resets: each is
//! woken shortly after and told, once, to continue.
//!
//! The transcript is read again just before anything is typed: Claude Code has a timer of its
//! own that continues a limited conversation within about two minutes of the reset while its
//! process is alive. Whichever comes first, the other then finds the conversation has moved on.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nex_host::clis::UsageLimit;
use nex_host::proto::{MessageKind, Payload, Status};

use super::rouse;
use crate::daemon::agent::{Agent, Held};
use crate::daemon::log;
use crate::daemon::mail::{self, Draft};
use crate::daemon::state::State;
use crate::util::now_ms;

/// How long after its limit resets an agent is woken.
const AFTER_RESET: Duration = Duration::from_secs(30);
/// How long Claude Code gets to continue by itself in an agent that is awake at the reset
/// (woken by someone).
const OWN_TIMER: Duration = Duration::from_secs(3 * 60);
/// How long between two wakes: several agents usually share one reset.
const APART: Duration = Duration::from_secs(5);
/// How long ago something must have been typed in before the transcript is trusted: it isn't
/// there at once.
const TYPED_MS: u64 = 3000;
/// What an agent is told.
const CONTINUE: &str =
    "Your usage limit has reset. Continue the task you were working on when the limit was reached; do not repeat work that is already complete.";

/// Continues agents that were put to sleep stopped by a usage limit, once it resets.
pub struct Continuer {
    /// Wake this long after the reset.
    pub(super) after_reset: Duration,
    /// For one awake at the reset, how long Claude Code gets to continue it by itself.
    pub(super) own_timer: Duration,
    /// Between two wakes.
    pub(super) apart: Duration,
    last_wake: Option<Instant>,
}

impl Default for Continuer {
    fn default() -> Self {
        Continuer { after_reset: AFTER_RESET, own_timer: OWN_TIMER, apart: APART, last_wake: None }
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
            return;
        }
        if a.resting() {
            if held.woken {
                // Nothing happens if a wake is under way.
                return rouse(a);
            }
            if self.last_wake.is_some_and(|at| at.elapsed() < self.apart) {
                return;
            }
            // The conversation may have been carried on elsewhere.
            if self.current(a, &held, now).is_some() {
                a.set_held(Some(Held { woken: true, ..held }));
                self.last_wake = Some(Instant::now());
                log(&format!("{} ({}): its usage limit has reset, waking it to continue", a.name, a.id));
                rouse(a);
            }
            return;
        }
        if !held.woken {
            let passed = held.passed.unwrap_or_else(Instant::now);
            if held.passed.is_none() {
                a.set_held(Some(Held { passed: Some(passed), ..held.clone() }));
            }
            if passed.elapsed() < self.own_timer {
                return;
            }
        }
        if !mail::can_take(a) || a.session(now).status != Status::Idle {
            return;
        }
        let quiet = |at: u64| now.saturating_sub(at) >= TYPED_MS;
        if !quiet(a.last_input.load(Ordering::Relaxed)) || !quiet(a.last_message.load(Ordering::Relaxed)) {
            return;
        }
        let Some(limit) = self.current(a, &held, now) else { return };
        a.continued(limit);
        let draft = Draft { from: Some(mail::NEX.into()), to: a.id.clone(), kind: MessageKind::Note, payload: Payload::text(CONTINUE) };
        if let Err(e) = mail::post(state, draft, false) {
            log(&format!("continuing {} ({}): {e}", a.name, a.id));
        }
    }

    /// When an agent whose limit resets at `resets_at` is to be seen to (unix ms).
    fn due(&self, resets_at: u64) -> u64 {
        resets_at.saturating_add(u64::try_from(self.after_reset.as_millis()).unwrap_or(u64::MAX))
    }

    /// The limit `a` is still to be continued after, its reset past, as its transcript has it
    /// now. Otherwise what's held is dropped, or moved to the new reset if it hit one again.
    fn current(&self, a: &Agent, held: &Held, now: u64) -> Option<UsageLimit> {
        let session_id = a.session(now).claude.and_then(|c| c.session_id).unwrap_or_else(|| held.session_id.clone());
        let limit = a.look_at_limit(&session_id, now).filter(|l| !a.was_continued(*l));
        let Some((limit, resets_at)) = limit.and_then(|l| Some((l, l.resets_at?))) else {
            a.set_held(None);
            return None;
        };
        if now < self.due(resets_at) {
            a.set_held(Some(Held { session_id, resets_at, woken: false, passed: None }));
            return None;
        }
        Some(limit)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::daemon::testing::{kill_all, start_kind, state};

    fn held(resets_at: u64) -> Held {
        Held { session_id: "0b9c5d1e-0000-0000-0000-000000000000".into(), resets_at, woken: false, passed: None }
    }

    #[test]
    fn a_conversation_that_has_moved_on_is_not_woken() {
        // A program named `claude`, so it can be put to sleep.
        let dir = std::env::temp_dir().join(format!("nex-continue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let state = state();
        let a = start_kind(&state, "a1", "dev", &[script.to_str().unwrap()], None, "claude");
        assert!(a.doze(a.rest(now_ms()).expect("it can sleep")));
        a.set_held(Some(held(now_ms() - 60_000)));
        Continuer::default().check(&state);
        assert!(a.held().is_none());
        assert!(a.resting(), "not woken");
        kill_all(&state);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_whose_reset_is_ahead_is_left_alone() {
        let state = state();
        let a = start_kind(&state, "a1", "dev", &["sleep", "30"], None, "claude");
        let resets_at = now_ms() + 60_000;
        a.set_held(Some(held(resets_at)));
        Continuer::default().check(&state);
        let h = a.held().expect("still held");
        assert_eq!((h.resets_at, h.woken, h.passed), (resets_at, false, None));
        kill_all(&state);
    }
}
