//! When a stage's report is due. Time an agent was stopped by a Claude usage limit doesn't
//! count, nor does time the computer was suspended: it's late only once it has had its
//! timeout's worth of time awake and not stopped by a limit.

use std::time::Duration;

use nex_host::awake::Moment;
use nex_host::proto::LimitedSpan;

/// How soon to look again at one past its time that was stopped by a limit for part of it.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// When a stage's report is due: `timeout` after it started, not counting time stopped by a
/// usage limit.
#[derive(Debug, Clone, Copy)]
pub struct Due {
    started: Moment,
    timeout: Duration,
    look: Moment,
}

impl Due {
    pub fn new(now: Moment, timeout: Duration) -> Due {
        Due { started: now, timeout, look: now + timeout }
    }

    /// Until it's worth asking [`Due::late`] again (zero: now).
    pub fn left(&self, now: Moment) -> Duration {
        self.look.since(now)
    }

    /// Whether it's late. `limited` says how much of the time awake since then (unix ms) the
    /// agent was stopped by a limit; only asked once the plain time is up.
    pub fn late(&mut self, now: Moment, limited: impl FnOnce(u64) -> Duration) -> bool {
        if !self.left(now).is_zero() {
            return false;
        }
        // Always from the original start, so no limit is counted twice.
        let since = now.since(self.started);
        let spent = since - limited(self.started.wall).min(since);
        if spent >= self.timeout {
            return true;
        }
        self.look = now + (self.timeout - spent).max(LOOK_AGAIN);
        false
    }
}

/// How much of the time from `from` to `now` (unix ms) falls in `spans`, leaving out what the
/// computer was suspended for (`suspended`, in ms, between two times).
pub fn limited_since(spans: &[LimitedSpan], from: u64, now: u64, suspended: impl Fn(u64, u64) -> u64) -> Duration {
    let mut within: Vec<(u64, u64)> = spans.iter().map(|s| (s.from.max(from), s.to.unwrap_or(now).min(now))).filter(|(from, to)| from < to).collect();
    within.sort_unstable();
    // In order of start, each adds only what's past the ones before it.
    let mut counted = from;
    let mut total = 0u64;
    for (from, to) in within {
        let from = from.max(counted);
        if from < to {
            total = total.saturating_add((to - from).saturating_sub(suspended(from, to)));
            counted = to;
        }
    }
    Duration::from_millis(total)
}

#[cfg(test)]
mod tests {
    use nex_host::awake::Suspends;

    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);
    const HOUR: Duration = Duration::from_secs(3600);
    const T: Duration = Duration::from_secs(2 * 3600);

    #[test]
    fn late_at_its_timeout_and_no_limit_is_asked_about_before() {
        let now = Moment::now();
        let mut due = Due::new(now, T);
        assert_eq!(due.left(now), T);
        assert!(!due.late(now + HOUR, |_| panic!("not asked before the time is up")));
        assert!(due.late(now + T, |_| Duration::ZERO));
        assert_eq!(due.left(now + T), Duration::ZERO);
    }

    #[test]
    fn time_stopped_by_a_limit_is_added() {
        let now = Moment::now();
        let mut due = Due::new(now, T);
        assert!(!due.late(now + T, |_| 5 * HOUR));
        assert!(!due.late(now + (7 * HOUR - MINUTE), |_| 5 * HOUR));
        assert!(due.late(now + 7 * HOUR, |_| 5 * HOUR));
    }

    #[test]
    fn never_late_while_still_stopped() {
        let now = Moment::now();
        let mut due = Due::new(now, T);
        // Stopped from the first hour on, and still.
        let mut at = now + T;
        for _ in 0..100 {
            assert!(!due.late(at, |from| Duration::from_millis(at.wall - from) - HOUR));
            assert!(due.left(at) >= LOOK_AGAIN);
            at = at + due.left(at);
        }
        // Even with all but a moment of its time used.
        let mut due = Due::new(now, T);
        assert!(!due.late(now + T, |_| Duration::from_millis(1)));
        assert_eq!(due.left(now + T), LOOK_AGAIN);
    }

    fn span(from: u64, to: Option<u64>) -> LimitedSpan {
        LimitedSpan { from, to }
    }

    fn since(spans: &[LimitedSpan]) -> u64 {
        // From 4000 to 5000.
        u64::try_from(limited_since(spans, 4000, 5000, |_, _| 0).as_millis()).unwrap()
    }

    #[test]
    fn limited_time_since_the_start() {
        assert_eq!(since(&[]), 0);
        assert_eq!(since(&[span(1000, Some(2000))]), 0, "before it");
        assert_eq!(since(&[span(3500, Some(4200))]), 200, "across its edge");
        assert_eq!(since(&[span(4700, None)]), 300, "still stopped");
        assert_eq!(since(&[span(4100, Some(4500)), span(4300, Some(4600)), span(4200, Some(4400))]), 500, "overlapping");
        assert_eq!(since(&[span(4500, Some(4100))]), 0, "backwards");
        assert_eq!(since(&[span(6000, Some(7000)), span(6000, None)]), 0, "in the future");
        assert_eq!(since(&[span(4600, Some(4700)), span(4100, Some(4200))]), 200, "two, once each");
        assert_eq!(limited_since(&[span(0, None)], 0, 5000, |_, _| 0), Duration::from_secs(5));
    }

    /// Both clocks through a run: `awake` minutes, then a suspend of so many, and so on.
    struct Clocks {
        now: Moment,
        suspends: Suspends,
    }

    impl Clocks {
        fn new() -> Clocks {
            let now = Moment::now();
            let mut suspends = Suspends::default();
            suspends.sample(now);
            Clocks { now, suspends }
        }

        fn awake(&mut self, minutes: u32) {
            self.now = self.now + minutes * MINUTE;
            self.suspends.sample(self.now);
        }

        fn suspended(&mut self, minutes: u32) {
            self.now.wall = (self.now + minutes * MINUTE).wall;
            self.suspends.sample(self.now);
        }

        fn late(&self, due: &mut Due, spans: &[LimitedSpan]) -> bool {
            due.late(self.now, |from| limited_since(spans, from, self.now.wall, |a, b| self.suspends.within(a, b)))
        }
    }

    /// `minutes` after `start`, in unix ms.
    fn at(start: Moment, minutes: u32) -> u64 {
        (start + minutes * MINUTE).wall
    }

    #[test]
    fn a_limit_from_before_a_suspend_still_counts_after_it() {
        // Limited from 0:10 to 5:05 with the computer suspended from 1:00 to 10:00: 50 minutes
        // of it awake.
        let mut c = Clocks::new();
        let start = c.now;
        let spans = [span(at(start, 10), Some(at(start, 305)))];
        let mut due = Due::new(start, T);
        c.awake(60);
        c.suspended(540);
        c.awake(60);
        assert!(!c.late(&mut due, &spans), "120 minutes awake, 70 of them not limited");
        assert_eq!(due.left(c.now), 50 * MINUTE);
        c.awake(49);
        assert!(!c.late(&mut due, &spans));
        c.awake(1);
        assert!(c.late(&mut due, &spans));
    }

    #[test]
    fn a_suspend_inside_a_limit_gives_no_extra_time() {
        // Limited from 0:10 to 5:10, suspended from 0:20 to 5:00: 20 minutes of it awake.
        let mut c = Clocks::new();
        let start = c.now;
        let spans = [span(at(start, 10), Some(at(start, 310)))];
        let mut due = Due::new(start, T);
        c.awake(20);
        c.suspended(280);
        c.awake(100);
        assert!(!c.late(&mut due, &spans));
        c.awake(20);
        assert!(c.late(&mut due, &spans), "140 minutes awake, 20 of them limited");
    }

    #[test]
    fn two_limits_both_count_once_each() {
        let now = Moment::now();
        // In half hours: stopped from 1h to 2h, and from 2h30 to 3h30.
        let half = HOUR / 2;
        let ms = |n: u32| (now + n * half).wall;
        let spans = [span(ms(2), Some(ms(4))), span(ms(5), Some(ms(7)))];
        let mut due = Due::new(now, T);
        for n in [4, 6, 7] {
            assert!(!due.late(now + n * half, |from| limited_since(&spans, from, ms(n), |_, _| 0)), "at {n} half hours");
        }
        assert!(due.late(now + 8 * half, |from| limited_since(&spans, from, ms(8), |_, _| 0)));
    }
}
