//! Telling the time the computer was awake from the time on the clock.
//!
//! `Instant` stands still while the computer is suspended and the wall clock doesn't. What an
//! agent's files say is in wall-clock time, and how long something may take is in time awake,
//! so whoever compares the two needs to know when the computer was suspended: [`Suspends`]
//! notices by reading both clocks side by side, and [`suspended`] asks the one this process
//! keeps ([`watch`]). A wall clock set forward looks the same, and is to be left out as well.

use std::ops::Add;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::util::{Locked, now_ms};

/// How often [`watch`] reads the clocks: how closely a suspend is placed.
const EVERY: Duration = Duration::from_secs(1);
/// The clocks this far apart since they were last read means a suspend (ms).
const STEP_MS: u64 = 2000;
/// How many suspends are remembered.
const KEPT: usize = 256;

/// One moment on both clocks.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    /// Stands still during a suspend.
    pub awake: Instant,
    /// Unix ms.
    pub wall: u64,
}

impl Moment {
    pub fn now() -> Moment {
        Moment { awake: Instant::now(), wall: now_ms() }
    }

    /// The time awake since `earlier`.
    pub fn since(&self, earlier: Moment) -> Duration {
        self.awake.saturating_duration_since(earlier.awake)
    }
}

/// So much later, awake all along.
impl Add<Duration> for Moment {
    type Output = Moment;

    fn add(self, d: Duration) -> Moment {
        Moment { awake: self.awake + d, wall: self.wall.saturating_add(millis(d)) }
    }
}

/// `d` in whole ms.
pub fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// When the computer was suspended, as far as reading both clocks now and then tells.
#[derive(Default)]
pub struct Suspends {
    last: Option<Moment>,
    /// From and to (unix ms), oldest first.
    spans: Vec<(u64, u64)>,
}

impl Suspends {
    /// Both clocks read `now`: whatever the wall clock is ahead by was a suspend.
    pub fn sample(&mut self, now: Moment) {
        // If the clock was set back, what's still to come wasn't suspended.
        self.spans.retain_mut(|(from, to)| {
            *to = now.wall.min(*to);
            from < to
        });
        if let Some(last) = self.last.replace(now) {
            let gap = now.wall.saturating_sub(last.wall).saturating_sub(millis(now.since(last)));
            if gap >= STEP_MS {
                self.spans.push((now.wall - gap, now.wall));
                let extra = self.spans.len().saturating_sub(KEPT);
                self.spans.drain(..extra);
            }
        }
    }

    /// How much of `from` to `to` (unix ms) the computer was suspended, in ms.
    pub fn within(&self, from: u64, to: u64) -> u64 {
        let total: u64 = self.spans.iter().map(|&(a, b)| b.min(to).saturating_sub(a.max(from))).sum();
        total.min(to.saturating_sub(from))
    }
}

/// The one this process keeps.
fn kept() -> MutexGuard<'static, Suspends> {
    static KEPT: OnceLock<Mutex<Suspends>> = OnceLock::new();
    KEPT.get_or_init(Mutex::default).locked()
}

/// Keep track of suspends from now on, for as long as this process runs.
pub fn watch() {
    kept().sample(Moment::now());
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(EVERY);
            kept().sample(Moment::now());
        }
    });
}

/// How much of `from` to `to` (unix ms) the computer was suspended, in ms, as far as
/// [`watch`] has seen (a suspend that just ended included).
pub fn suspended(from: u64, to: u64) -> u64 {
    let mut kept = kept();
    kept.sample(Moment::now());
    kept.within(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn a_suspend_is_what_only_the_wall_clock_saw() {
        let start = Moment { awake: Instant::now(), wall: 100_000 };
        let mut s = Suspends::default();
        s.sample(start);
        s.sample(start + S);
        assert_eq!(s.within(0, u64::MAX), 0);
        // Suspended for 60 s between two samples a second apart.
        let after = Moment { wall: start.wall + 62_000, ..start + 2 * S };
        s.sample(after);
        s.sample(after + 5 * S);
        assert_eq!(s.spans, [(102_000, 162_000)]);
        assert_eq!(s.within(0, u64::MAX), 60_000);
        assert_eq!(s.within(152_000, 170_000), 10_000);
        assert_eq!(s.within(110_000, 111_000), 1000);
        assert_eq!(s.within(170_000, 180_000), 0);
        assert_eq!(s.within(180_000, 110_000), 0, "backwards");
    }

    #[test]
    fn a_late_sample_or_a_clock_set_back_is_no_suspend() {
        let start = Moment { awake: Instant::now(), wall: 100_000 };
        let mut s = Suspends::default();
        s.sample(start);
        s.sample(start + 600 * S);
        s.sample(Moment { wall: 50_000, ..start + 601 * S });
        s.sample(Moment { wall: 51_500, ..start + 602 * S });
        assert!(s.spans.is_empty(), "{:?}", s.spans);
    }

    #[test]
    fn a_clock_set_forward_and_back_leaves_nothing_to_come() {
        let start = Moment { awake: Instant::now(), wall: 100_000 };
        let mut s = Suspends::default();
        s.sample(start);
        s.sample(Moment { wall: 3_700_000, ..start + S });
        assert_eq!(s.within(0, u64::MAX), 3_599_000);
        // Put right ten seconds later.
        s.sample(start + 11 * S);
        assert_eq!(s.within(111_000, u64::MAX), 0);
        // Put right to before it was set forward.
        s.sample(Moment { wall: 90_000, ..start + 12 * S });
        assert!(s.spans.is_empty(), "{:?}", s.spans);
    }
}
