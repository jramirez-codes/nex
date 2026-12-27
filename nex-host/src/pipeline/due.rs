//! When a stage's report is due. Time an agent was stopped by a Claude usage limit doesn't
//! count: it's late only once it has had its timeout's worth of time not stopped by one.

use std::time::{Duration, Instant};

use nex_host::proto::LimitedSpan;

/// How soon to look again at one past its time that was stopped by a limit for part of it.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// When a stage's report is due: `timeout` after it started, not counting time stopped by a usage limit.
#[derive(Debug, Clone, Copy)]
pub struct Due {
    started: Instant,
    timeout: Duration,
    look: Instant,
}

impl Due {
    pub fn new(now: Instant, timeout: Duration) -> Due {
        Due { started: now, timeout, look: now + timeout }
    }

    /// Until it's worth asking [`Due::late`] again (zero: now).
    pub fn left(&self, now: Instant) -> Duration {
        self.look.saturating_duration_since(now)
    }

    /// Whether it's late. `limited` says how much of the last so-long the agent was stopped
    /// by a limit; only asked once the plain time is up.
    pub fn late(&mut self, now: Instant, limited: impl FnOnce(Duration) -> Duration) -> bool {
        if now < self.look {
            return false;
        }
        // Always from the original start, so no limit is counted twice.
        let since = now.saturating_duration_since(self.started);
        let spent = since - limited(since).min(since);
        if spent >= self.timeout {
            return true;
        }
        self.look = now + (self.timeout - spent).max(LOOK_AGAIN);
        false
    }
}

/// How much of the last `window` before `now` (unix ms) falls in `spans`.
pub fn limited_within(spans: &[LimitedSpan], window: Duration, now: u64) -> Duration {
    let start = now.saturating_sub(u64::try_from(window.as_millis()).unwrap_or(u64::MAX));
    let mut within: Vec<(u64, u64)> =
        spans.iter().map(|s| (s.from.max(start), s.to.unwrap_or(now).min(now))).filter(|(from, to)| from < to).collect();
    within.sort_unstable();
    // In order of start, each adds only what's past the ones before it.
    let mut counted = start;
    let mut total = 0u64;
    for (from, to) in within {
        total = total.saturating_add(to.saturating_sub(from.max(counted)));
        counted = counted.max(to);
    }
    Duration::from_millis(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);
    const T: Duration = Duration::from_secs(2 * 3600);

    #[test]
    fn late_at_its_timeout_and_no_limit_is_asked_about_before() {
        let now = Instant::now();
        let mut due = Due::new(now, T);
        assert_eq!(due.left(now), T);
        assert!(!due.late(now + HOUR, |_| panic!("not asked before the time is up")));
        assert!(due.late(now + T, |_| Duration::ZERO));
        assert_eq!(due.left(now + T), Duration::ZERO);
    }

    #[test]
    fn time_stopped_by_a_limit_is_added() {
        let now = Instant::now();
        let mut due = Due::new(now, T);
        assert!(!due.late(now + T, |_| 5 * HOUR));
        assert!(!due.late(now + 7 * HOUR - Duration::from_secs(60), |_| 5 * HOUR));
        assert!(due.late(now + 7 * HOUR, |_| 5 * HOUR));
    }

    #[test]
    fn never_late_while_still_stopped() {
        let now = Instant::now();
        let mut due = Due::new(now, T);
        // Stopped from the first hour on, and still.
        let mut at = now + T;
        for _ in 0..100 {
            assert!(!due.late(at, |since| since - HOUR));
            assert!(due.left(at) >= LOOK_AGAIN);
            at += due.left(at);
        }
        // Even with all but a moment of its time used.
        let mut due = Due::new(now, T);
        assert!(!due.late(now + T, |_| Duration::from_millis(1)));
        assert_eq!(due.left(now + T), LOOK_AGAIN);
    }

    fn span(from: u64, to: Option<u64>) -> LimitedSpan {
        LimitedSpan { from, to }
    }

    fn within(spans: &[LimitedSpan]) -> u64 {
        // The last 1000 ms before 5000.
        u64::try_from(limited_within(spans, Duration::from_millis(1000), 5000).as_millis()).unwrap()
    }

    #[test]
    fn limited_time_within_the_window() {
        assert_eq!(within(&[]), 0);
        assert_eq!(within(&[span(1000, Some(2000))]), 0, "before it");
        assert_eq!(within(&[span(3500, Some(4200))]), 200, "across its edge");
        assert_eq!(within(&[span(4700, None)]), 300, "still stopped");
        assert_eq!(within(&[span(4100, Some(4500)), span(4300, Some(4600)), span(4200, Some(4400))]), 500, "overlapping");
        assert_eq!(within(&[span(4500, Some(4100))]), 0, "backwards");
        assert_eq!(within(&[span(6000, Some(7000)), span(6000, None)]), 0, "in the future");
        assert_eq!(within(&[span(4600, Some(4700)), span(4100, Some(4200))]), 200, "two, once each");
        assert_eq!(limited_within(&[span(0, None)], Duration::MAX, 5000), Duration::from_secs(5));
    }

    #[test]
    fn two_limits_both_count_once_each() {
        let now = Instant::now();
        // Half hours in unix ms: stopped from 1h to 2h, and from 2h30 to 3h30.
        let half = HOUR / 2;
        let ms = |n: u32| u64::try_from((n * half).as_millis()).unwrap();
        let spans = [span(ms(2), Some(ms(4))), span(ms(5), Some(ms(7)))];
        let mut due = Due::new(now, T);
        for n in [4, 6, 7] {
            assert!(!due.late(now + n * half, |w| limited_within(&spans, w, ms(n))), "at {n} half hours");
        }
        assert!(due.late(now + 8 * half, |w| limited_within(&spans, w, ms(8))));
    }
}
