//! The messages agents send each other, and sub-agents starting and finishing, as the Agents
//! pane shows them: a ball along the line between the two ([`Event`]).
//!
//! Every poll the app reports what each host and each agent with sub-agents says now;
//! [`Traffic`] remembers what it has seen, and turns what's new into events.

use std::collections::{HashMap, HashSet, VecDeque};
use std::mem;
use std::time::{Duration, Instant};

use nex_host::proto::{HEARTBEAT_SECS, MessageKind, Sent, SubAgent, USER, Verdict};

use crate::agents::model::{AgentKey, remote_key, sub_key};

/// The most events kept: more than a view could still be about to draw.
const EVENTS_KEEP: usize = 64;
/// Rounds further apart than this start over. An idle window has a round only when a host says
/// something, which one being watched does at least every [`HEARTBEAT_SECS`]: longer, and no
/// frames were drawn (the window was hidden), so what is new by now is old news.
const ROUND_GAP: Duration = Duration::from_secs(HEARTBEAT_SECS + 5);

/// What an event is about, which is its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A task, a note, a sub-agent starting, or a kind this version doesn't know.
    Plain,
    /// A question.
    Ask,
    /// An answer, a report that's approved or has no verdict, a sub-agent finishing.
    Good,
    /// A report asking for changes.
    Changes,
    /// A report of a failure.
    Failed,
}

/// Something that went from one agent to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Counts up, never reused: a view draws each once by keeping the last it saw.
    pub serial: u64,
    pub from: AgentKey,
    pub to: AgentKey,
    pub tone: Tone,
    /// When it was noticed here (the hosts' clocks aren't this machine's).
    pub at: Instant,
}

/// What has been seen of the agents' messages, and the latest of them. Kept by the app, read
/// by every Agents pane.
///
/// A poll is one round: [`Traffic::start_round`], [`Traffic::host`] for each host being heard
/// from, [`Traffic::subs`] for each agent whose sub-agents are known, then
/// [`Traffic::end_round`].
#[derive(Debug, Default)]
pub struct Traffic {
    events: VecDeque<Event>,
    /// The last event's serial.
    serial: u64,
    /// Each host's messages as of the last finished round: id and time sent, both, since ids
    /// start over with the daemon.
    hosts: HashMap<String, HashSet<(String, u64)>>,
    /// Each lead's sub-agents as of the last finished round.
    leads: HashMap<AgentKey, Lead>,
    /// `hosts` for the round under way.
    next_hosts: HashMap<String, HashSet<(String, u64)>>,
    /// `leads` for the round under way.
    next_leads: HashMap<AgentKey, Lead>,
    /// When the last round started.
    round: Option<Instant>,
}

/// What a lead reported.
#[derive(Debug)]
struct Lead {
    /// The conversation it was in, for a CLI that says.
    conversation: Option<String>,
    /// Its sub-agents, and whether each is done.
    subs: HashMap<AgentKey, bool>,
}

impl Traffic {
    /// The latest events, oldest first (their serials rise).
    pub fn events(&self) -> impl DoubleEndedIterator<Item = &Event> {
        self.events.iter()
    }

    /// Add an event, dropping the oldest beyond [`EVENTS_KEEP`].
    pub(in crate::agents) fn push(&mut self, from: AgentKey, to: AgentKey, tone: Tone, at: Instant) {
        self.serial += 1;
        self.events.push_back(Event { serial: self.serial, from, to, tone, at });
        if self.events.len() > EVENTS_KEEP {
            self.events.pop_front();
        }
    }

    /// A round of reports begins. After a long gap every report is a first one again.
    pub fn start_round(&mut self, now: Instant) {
        if self.round.is_some_and(|last| now.saturating_duration_since(last) > ROUND_GAP) {
            self.hosts.clear();
            self.leads.clear();
        }
        self.round = Some(now);
    }

    /// What `host` (as [`remote_key`](crate::agents::model::remote_key) takes it) says was
    /// sent there lately. Its first report only marks its messages as seen.
    pub fn host(&mut self, host: &str, mail: &[Sent], now: Instant) {
        let before = self.hosts.get(host);
        // Two ssh names may reach one host, each reporting it in the same round.
        let marked = self.next_hosts.entry(host.to_string()).or_default();
        let mut new = Vec::new();
        for m in mail {
            let id = (m.id.clone(), m.sent);
            let unseen = before.is_some_and(|seen| !seen.contains(&id));
            // Only messages between two agents have a line to travel.
            let between = m.from != m.to && ![&m.from, &m.to].iter().any(|a| *a == USER || *a == "nex");
            if marked.insert(id) && unseen && between {
                new.push((remote_key(host, &m.from), remote_key(host, &m.to), tone(m)));
            }
        }
        for (from, to, tone) in new {
            self.push(from, to, tone, now);
        }
    }

    /// The sub-agents `lead` has now in `conversation` (`None` for a CLI that doesn't say). Its
    /// first report, and its first in another conversation, only mark them as seen.
    pub fn subs(&mut self, lead: AgentKey, conversation: Option<&str>, subs: &[SubAgent], now: Instant) {
        // The first report of a round wins.
        if self.next_leads.contains_key(&lead) {
            return;
        }
        let before = self.leads.get(&lead).filter(|l| l.conversation.as_deref() == conversation);
        let mut marked = HashMap::new();
        let mut new = Vec::new();
        for sub in subs {
            let key = sub_key(lead, &sub.id);
            marked.insert(key, sub.done);
            let Some(before) = before else { continue };
            let was_done = before.subs.get(&key).copied();
            if was_done.is_none() {
                new.push((lead, key, Tone::Plain));
            }
            if sub.done && was_done != Some(true) {
                new.push((key, lead, Tone::Good));
            }
        }
        self.next_leads.insert(lead, Lead { conversation: conversation.map(str::to_string), subs: marked });
        for (from, to, tone) in new {
            self.push(from, to, tone, now);
        }
    }

    /// Every host and lead has reported: forget those that didn't, and what those that did
    /// no longer list.
    pub fn end_round(&mut self) {
        self.hosts = mem::take(&mut self.next_hosts);
        self.leads = mem::take(&mut self.next_leads);
    }

    /// Nothing shows the agents: forget everything seen, so the next reports are first ones.
    /// Serials go on from where they were.
    pub fn reset(&mut self) {
        self.events.clear();
        self.hosts.clear();
        self.leads.clear();
        self.next_hosts.clear();
        self.next_leads.clear();
        self.round = None;
    }
}

/// The color of a message's ball.
fn tone(m: &Sent) -> Tone {
    match m.kind {
        MessageKind::Task | MessageKind::Note | MessageKind::Unknown => Tone::Plain,
        MessageKind::Ask => Tone::Ask,
        MessageKind::Reply => Tone::Good,
        MessageKind::Done => match m.verdict {
            Some(Verdict::Changes) => Tone::Changes,
            Some(Verdict::Failed) => Tone::Failed,
            Some(Verdict::Approved | Verdict::Unknown) | None => Tone::Good,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(id: &str, from: &str, to: &str, at: u64) -> Sent {
        Sent { id: id.into(), from: from.into(), to: to.into(), kind: MessageKind::Task, verdict: None, sent: at }
    }

    fn sub(id: &str, done: bool) -> SubAgent {
        SubAgent { id: id.into(), name: "look around".into(), role: None, started: 1, done }
    }

    fn lead() -> AgentKey {
        remote_key("demo", "a1b2c3d4")
    }

    /// One round in which only `demo` reports.
    fn mail(t: &mut Traffic, mail: &[Sent]) {
        t.host("demo", mail, Instant::now());
        t.end_round();
    }

    /// One round in which only [`lead`] reports.
    fn round(t: &mut Traffic, subs: &[SubAgent]) {
        t.subs(lead(), None, subs, Instant::now());
        t.end_round();
    }

    fn ways(t: &Traffic) -> Vec<(AgentKey, AgentKey, Tone)> {
        t.events().map(|e| (e.from, e.to, e.tone)).collect()
    }

    fn way(from: &str, to: &str) -> (AgentKey, AgentKey, Tone) {
        (remote_key("demo", from), remote_key("demo", to), Tone::Plain)
    }

    #[test]
    fn a_hosts_first_report_makes_no_events_and_each_new_message_makes_one() {
        let mut t = Traffic::default();
        let old = [sent("m1", "a", "b", 1), sent("m2", "b", "a", 2)];
        mail(&mut t, &old);
        assert_eq!(t.events().count(), 0);

        let mut now = old.to_vec();
        now.push(sent("m3", "a", "b", 3));
        mail(&mut t, &now);
        assert_eq!(ways(&t), [way("a", "b")]);
        assert_eq!(t.events().next().map(|e| e.serial), Some(1));
        mail(&mut t, &now);
        assert_eq!(t.events().count(), 1);

        now.extend([sent("m4", "b", "a", 4), sent("m5", "a", "c", 5)]);
        mail(&mut t, &now);
        assert_eq!(ways(&t), [way("a", "b"), way("b", "a"), way("a", "c")]);
        assert_eq!(t.events().map(|e| e.serial).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn a_hosts_first_report_may_come_in_two_parts() {
        let mut t = Traffic::default();
        t.host("demo", &[sent("m1", "a", "b", 1)], Instant::now());
        t.host("demo", &[sent("m2", "a", "b", 2)], Instant::now());
        t.end_round();
        assert_eq!(t.events().count(), 0);

        // Both names report the same new message: one event.
        let new = [sent("m3", "a", "b", 3)];
        t.host("demo", &new, Instant::now());
        t.host("demo", &new, Instant::now());
        t.end_round();
        assert_eq!(t.events().count(), 1);
    }

    #[test]
    fn a_restarted_daemon_reusing_an_id_makes_an_event() {
        let mut t = Traffic::default();
        mail(&mut t, &[sent("m1", "a", "b", 1)]);
        mail(&mut t, &[sent("m1", "a", "b", 9)]);
        assert_eq!(ways(&t), [way("a", "b")]);
    }

    #[test]
    fn messages_without_two_agents_make_no_events() {
        let mut t = Traffic::default();
        mail(&mut t, &[]);
        let all = [sent("m1", USER, "a", 1), sent("m2", "a", USER, 2), sent("m3", "nex", "a", 3), sent("m4", "a", "nex", 4), sent("m5", "a", "a", 5)];
        mail(&mut t, &all);
        assert_eq!(t.events().count(), 0);
    }

    #[test]
    fn every_kind_and_verdict_has_its_tone() {
        use MessageKind::{Ask, Done, Note, Reply, Task, Unknown};
        let cases = [
            (Task, None, Tone::Plain),
            (Note, None, Tone::Plain),
            (Unknown, None, Tone::Plain),
            (Ask, None, Tone::Ask),
            (Reply, None, Tone::Good),
            (Done, None, Tone::Good),
            (Done, Some(Verdict::Approved), Tone::Good),
            (Done, Some(Verdict::Unknown), Tone::Good),
            (Done, Some(Verdict::Changes), Tone::Changes),
            (Done, Some(Verdict::Failed), Tone::Failed),
        ];
        for (kind, verdict, want) in cases {
            assert_eq!(tone(&Sent { kind, verdict, ..sent("m1", "a", "b", 1) }), want, "{kind:?} {verdict:?}");
        }
    }

    #[test]
    fn a_sub_agent_goes_down_when_it_starts_and_up_once_when_done() {
        let mut t = Traffic::default();
        let (lead, one, two) = (lead(), sub_key(lead(), "one"), sub_key(lead(), "two"));
        round(&mut t, &[sub("old", false)]);
        assert_eq!(t.events().count(), 0);

        round(&mut t, &[sub("old", false), sub("one", false)]);
        assert_eq!(ways(&t), [(lead, one, Tone::Plain)]);

        round(&mut t, &[sub("old", false), sub("one", true)]);
        round(&mut t, &[sub("old", false), sub("one", true)]);
        assert_eq!(ways(&t), [(lead, one, Tone::Plain), (one, lead, Tone::Good)]);

        round(&mut t, &[sub("two", true)]);
        assert_eq!(ways(&t)[2..], [(lead, two, Tone::Plain), (two, lead, Tone::Good)]);
    }

    #[test]
    fn the_first_report_of_a_lead_in_a_round_wins() {
        let mut t = Traffic::default();
        round(&mut t, &[]);
        t.subs(lead(), None, &[], Instant::now());
        t.subs(lead(), None, &[sub("one", false)], Instant::now());
        t.end_round();
        assert_eq!(t.events().count(), 0);
    }

    #[test]
    fn another_conversation_is_a_first_report() {
        let mut t = Traffic::default();
        let mut round = |conversation: Option<&str>, subs: &[SubAgent]| {
            t.subs(lead(), conversation, subs, Instant::now());
            t.end_round();
            t.events().count()
        };
        assert_eq!(round(Some("one"), &[sub("a", false)]), 0);
        assert_eq!(round(Some("two"), &[sub("b", false), sub("c", true)]), 0, "another one's list");
        assert_eq!(round(Some("two"), &[sub("b", true), sub("c", true)]), 1, "then what changes in it");
        assert_eq!(round(Some("one"), &[sub("a", true)]), 1, "and back");
    }

    #[test]
    fn a_long_gap_between_rounds_starts_over_and_a_heartbeats_doesnt() {
        let start = Instant::now();
        for (gap, events) in [(Duration::from_secs(HEARTBEAT_SECS), 2), (ROUND_GAP + Duration::from_millis(1), 0)] {
            let mut t = Traffic::default();
            for (at, mail, subs) in [(start, vec![], vec![]), (start + gap, vec![sent("m1", "a", "b", 1)], vec![sub("one", false)])] {
                t.start_round(at);
                t.host("demo", &mail, at);
                t.subs(lead(), None, &subs, at);
                t.end_round();
            }
            assert_eq!(t.events().count(), events, "after {gap:?}");
        }
    }

    #[test]
    fn whatever_skips_a_round_is_forgotten() {
        let mut t = Traffic::default();
        mail(&mut t, &[]);
        round(&mut t, &[]);
        // The host sat that round out, and the lead sits this one out.
        mail(&mut t, &[sent("m1", "a", "b", 1)]);
        round(&mut t, &[sub("one", false)]);
        assert_eq!(t.events().count(), 0);

        for n in 0..100 {
            t.host("demo", &[sent("m1", "a", "b", n)], Instant::now());
            t.subs(remote_key("demo", &n.to_string()), None, &[sub("one", false)], Instant::now());
            t.end_round();
        }
        assert_eq!(t.hosts.len(), 1);
        assert_eq!(t.hosts["demo"].len(), 1);
        assert_eq!(t.leads.len(), 1);
        assert!(t.next_hosts.is_empty() && t.next_leads.is_empty());
    }

    #[test]
    fn reset_forgets_everything_but_the_serial() {
        let mut t = Traffic::default();
        mail(&mut t, &[]);
        mail(&mut t, &[sent("m1", "a", "b", 1)]);
        round(&mut t, &[]);
        t.host("demo", &[], Instant::now());
        t.subs(lead(), None, &[], Instant::now());
        t.reset();
        assert_eq!(t.events().count(), 0);
        assert!(t.hosts.is_empty() && t.leads.is_empty() && t.next_hosts.is_empty() && t.next_leads.is_empty());

        mail(&mut t, &[sent("m2", "a", "b", 2)]);
        assert_eq!(t.events().count(), 0);
        mail(&mut t, &[sent("m3", "a", "b", 3)]);
        assert_eq!(t.events().map(|e| e.serial).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn only_the_latest_events_are_kept() {
        let mut t = Traffic::default();
        mail(&mut t, &[]);
        let many: Vec<_> = (0..70).map(|n| sent(&format!("m{n}"), "a", "b", n)).collect();
        mail(&mut t, &many);
        assert_eq!(t.events().count(), EVENTS_KEEP);
        assert_eq!(t.events().next().map(|e| e.serial), Some(7));
    }
}
