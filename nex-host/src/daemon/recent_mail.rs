//! Which messages were sent in the last few seconds, as `watch` reports them
//! ([`Sent`](crate::proto::Sent)).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use nex_host::proto::Sent;

/// The most messages kept.
const KEEP: usize = 64;
/// How long one is reported.
const REPORT_FOR: Duration = Duration::from_secs(5);

/// The last messages sent, oldest first, each with when.
#[derive(Debug, Default)]
pub struct RecentMail {
    ring: VecDeque<(Instant, Sent)>,
}

impl RecentMail {
    /// Note that a message was sent at `now`; the oldest beyond [`KEEP`] is dropped.
    pub fn add(&mut self, sent: Sent, now: Instant) {
        self.ring.push_back((now, sent));
        if self.ring.len() > KEEP {
            self.ring.pop_front();
        }
    }

    /// Those sent in the [`REPORT_FOR`] before `now`, oldest first; older ones are forgotten.
    pub fn list(&mut self, now: Instant) -> Vec<Sent> {
        while self.ring.front().is_some_and(|(at, _)| now.duration_since(*at) >= REPORT_FOR) {
            self.ring.pop_front();
        }
        self.ring.iter().map(|(_, sent)| sent.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use nex_host::proto::MessageKind;
    use nex_host::testing::msg;

    use super::*;

    fn sent(id: &str) -> Sent {
        Sent::from(&msg(id, "a1b2c3d4", "b7c1d2e3", MessageKind::Note))
    }

    fn ids(v: Vec<Sent>) -> Vec<String> {
        v.into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn lists_them_oldest_first() {
        let (mut recent, now) = (RecentMail::default(), Instant::now());
        recent.add(sent("m1"), now);
        recent.add(sent("m2"), now);
        assert_eq!(ids(recent.list(now)), ["m1", "m2"]);
    }

    #[test]
    fn old_ones_are_forgotten() {
        let (mut recent, start) = (RecentMail::default(), Instant::now());
        recent.add(sent("m1"), start);
        recent.add(sent("m2"), start + Duration::from_secs(1));
        assert_eq!(ids(recent.list(start + REPORT_FOR)), ["m2"]);
        assert_eq!(recent.ring.len(), 1);
    }

    #[test]
    fn only_the_last_ones_are_kept() {
        let (mut recent, now) = (RecentMail::default(), Instant::now());
        for i in 1..=KEEP + 1 {
            recent.add(sent(&format!("m{i}")), now);
        }
        let ids = ids(recent.list(now));
        assert_eq!((ids.len(), ids[0].as_str()), (KEEP, "m2"));
    }
}
