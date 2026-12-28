//! The agents seen at the last poll ([`Tracker`]), and how many are in each state
//! ([`Counts`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use crate::agents::model::{Agent, AgentKey, AgentKind, Agents, Probe, Status, next_generation};
use crate::pane::PaneId;

/// How many agents are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub needs_you: usize,
    pub done: usize,
    pub working: usize,
    pub idle: usize,
}

impl Counts {
    pub fn total(&self) -> usize {
        self.needs_you + self.done + self.working + self.idle
    }

    /// Each non-empty state as a phrase, most urgent first: "1 needs you", "2 working".
    pub fn parts(&self) -> Vec<(Status, String)> {
        Status::ALL
            .into_iter()
            .filter_map(|s| {
                let n = match s {
                    Status::NeedsYou => self.needs_you,
                    Status::Done => self.done,
                    Status::Working => self.working,
                    Status::Idle => self.idle,
                };
                let text = match s {
                    Status::NeedsYou => format!("{n} need{} you", if n == 1 { "s" } else { "" }),
                    Status::Done => format!("{n} done"),
                    Status::Working => format!("{n} working"),
                    Status::Idle => format!("{n} idle"),
                };
                (n > 0).then_some((s, text))
            })
            .collect()
    }

    /// One line for the pane's header: "1 needs you · 2 working · 1 idle".
    pub fn summary(&self) -> String {
        if self.total() == 0 {
            return "No agents running".into();
        }
        self.parts().into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(" · ")
    }

    /// The most urgent part alone, for the title bar's narrow label: "1 needs you".
    pub fn headline(&self) -> String {
        self.parts().into_iter().next().map_or_else(|| "None running".into(), |(_, t)| t)
    }
}

/// The counts with their wording, written out once when the counts change: the title bar and
/// the sidebar show it every frame.
struct Tally {
    counts: Counts,
    summary: String,
    headline: String,
}

impl Tally {
    fn new(counts: Counts) -> Tally {
        Tally { counts, summary: counts.summary(), headline: counts.headline() }
    }
}

impl Default for Tally {
    fn default() -> Tally {
        Tally::new(Counts::default())
    }
}

/// The agents seen at the last poll, and since when each has been doing what it does.
///
/// It also works out what the probes alone can't: an agent that stopped working while
/// nobody was looking at its pane is [`Status::Done`] (not idle) until someone does, and one
/// that became done or started needing you unseen lights its pane's tab (see
/// [`Tracker::wants_you`]), whether or not the program rang the bell.
#[derive(Default)]
pub struct Tracker {
    agents: Agents,
    /// How many of them are in each state, in numbers and words, as of the last change.
    tally: Tally,
    /// Each pipeline's status as its card shows it (see [`Tracker::pipeline_status`]), as of
    /// the last change.
    pipelines: HashMap<AgentKey, Status>,
    since: HashMap<AgentKey, (Status, Instant)>,
    /// When each stopped working (see [`Agent::finished`]).
    finished: HashMap<AgentKey, Instant>,
    /// The pane being looked at (the shown tab's focused pane, window focused).
    seen: Option<PaneId>,
    /// Agents that became done or started needing you since their pane was last looked at.
    unseen: HashSet<AgentKey>,
    /// An agent joined `unseen` since [`Tracker::take_alerted`] was last called.
    alerted: bool,
}

impl Tracker {
    /// Replace the list with what `probes` say at `now`, sorted: needs you, done, working,
    /// idle, then by tab and pane. A poll that finds every agent as it was keeps the list
    /// (and its generation) as it is.
    pub fn update(&mut self, probes: Vec<Probe>, now: Instant) {
        let mut since = HashMap::with_capacity(probes.len());
        let mut finished = HashMap::with_capacity(probes.len());
        let mut unseen = HashSet::new();
        let mut agents: Vec<Agent> = probes
            .into_iter()
            .map(|p| {
                let looked_at = self.seen.is_some() && p.shown_pane() == self.seen;
                let was = self.since.get(&p.pane).map(|&(s, _)| s);
                let mut status = p.status(now);
                // A pipeline prints a line per stage: that's not it finishing (its stages
                // finishing is what counts, and they have cards of their own).
                // A sub-agent says itself whether it finished, and its agent's pane is where
                // anything that wants you shows.
                let finishes = p.kind != AgentKind::Pipeline && !p.team.sub;
                if finishes && status == Status::Idle && matches!(was, Some(Status::Working | Status::Done)) && !looked_at {
                    status = Status::Done;
                }
                let changed_into = !p.team.sub && was.is_some() && was != Some(status) && matches!(status, Status::Done | Status::NeedsYou);
                if !looked_at && (changed_into || self.unseen.contains(&p.pane)) {
                    self.alerted |= !self.unseen.contains(&p.pane);
                    unseen.insert(p.pane);
                }
                let at = match self.since.get(&p.pane) {
                    Some(&(was, at)) if was == status => at,
                    _ => now,
                };
                since.insert(p.pane, (status, at));
                // Still stopped (Done, then Idle once seen): when it stopped, not when it was seen.
                let stopped = |s: Option<Status>| matches!(s, Some(Status::Idle | Status::Done));
                let done_at = match self.finished.get(&p.pane) {
                    Some(&t) if stopped(Some(status)) && stopped(was) => t,
                    _ => at,
                };
                finished.insert(p.pane, done_at);
                Agent {
                    pane: p.pane,
                    tab: p.tab,
                    kind: p.kind,
                    name: p.name(),
                    task: p.task().map(str::to_string),
                    session: p.session_name.clone(),
                    mark: p.mark.clone(),
                    cwd: p.cwd.clone(),
                    status,
                    since: at,
                    finished: done_at,
                    source: p.source.clone(),
                    team: p.team.clone(),
                }
            })
            .collect();
        agents.sort_by_key(order);
        self.since = since;
        self.finished = finished;
        self.unseen = unseen;
        let same = agents.len() == self.agents.len() && agents.iter().zip(self.agents.iter()).all(|(new, old)| *new == **old);
        if !same {
            self.agents = Agents::new(agents);
            self.recount();
        }
    }

    /// The list changed: count it again, and reword the counts if they came out different.
    fn recount(&mut self) {
        self.pipelines = pipeline_statuses(&self.agents);
        let mut c = Counts::default();
        for a in self.agents.iter().filter(|a| a.kind != AgentKind::Pipeline && !a.team.sub) {
            match a.status {
                Status::NeedsYou => c.needs_you += 1,
                Status::Done => c.done += 1,
                Status::Working => c.working += 1,
                Status::Idle => c.idle += 1,
            }
        }
        if c != self.tally.counts {
            self.tally = Tally::new(c);
        }
    }

    /// Someone is looking at `pane` (or at no pane: `None`), as of `now`. An agent on it that
    /// was done is idle now, and its tab stops asking for you. Cheap enough for every frame.
    pub fn mark_seen(&mut self, pane: Option<PaneId>, now: Instant) {
        self.seen = pane;
        let Some(pane) = pane else { return };
        let mut changed = false;
        for a in self.agents.list.iter_mut().filter(|a| a.shown_pane() == Some(pane)) {
            self.unseen.remove(&a.pane);
            if a.status == Status::Done {
                let a = Arc::make_mut(a);
                a.status = Status::Idle;
                a.since = now;
                self.since.insert(a.pane, (Status::Idle, now));
                changed = true;
            }
        }
        if changed {
            self.agents.list.sort_by_key(|a| order(a));
            self.agents.generation = next_generation();
            self.recount();
        }
    }

    /// Whether an agent shown in `pane` became done or started needing you since the pane
    /// was last looked at: its tab gets the attention dot.
    pub fn wants_you(&self, pane: PaneId) -> bool {
        self.unseen_in(pane).next().is_some()
    }

    /// The agents shown in `pane` that became done or started needing you since the pane was
    /// last looked at: what lights its tab (see [`wants_you`](Self::wants_you)).
    pub fn unseen_in(&self, pane: PaneId) -> impl Iterator<Item = &Arc<Agent>> + '_ {
        let any = !self.unseen.is_empty();
        self.agents.iter().filter(move |a| any && self.unseen.contains(&a.pane) && a.shown_pane() == Some(pane))
    }

    /// Whether an agent started wanting you since the last call (to flag the window).
    pub fn take_alerted(&mut self) -> bool {
        std::mem::take(&mut self.alerted)
    }

    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    /// The status of the pipeline with key `key`, as its card in the Agents pane shows it: a
    /// pipeline with stages is as far along as they are (its runner printing doesn't count;
    /// see [`groups`]), one inside a team its own. `None` if it isn't a pipeline.
    ///
    /// [`groups`]: crate::agents::group::groups
    pub fn pipeline_status(&self, key: AgentKey) -> Option<Status> {
        self.pipelines.get(&key).copied()
    }

    /// How many agents are in each state (a pipeline isn't one: its stages are; nor is a
    /// sub-agent: its agent is). Counted when the list changes, not here.
    pub fn counts(&self) -> Counts {
        self.tally.counts
    }

    /// [`Counts::summary`] of [`Tracker::counts`], written out when the counts last changed.
    pub fn summary(&self) -> &str {
        &self.tally.summary
    }

    /// [`Counts::headline`] of [`Tracker::counts`], written out when the counts last changed.
    pub fn headline(&self) -> &str {
        &self.tally.headline
    }
}

/// Each pipeline's status as the Agents pane's badge shows it: how its run stands
/// ([`Group::run_status`](crate::agents::group::Group::run_status)) of the run as the lead of
/// its stages, wherever it's listed ([`Board::runs`](crate::agents::group::Board::runs)).
fn pipeline_statuses(agents: &[Arc<Agent>]) -> HashMap<AgentKey, Status> {
    if !agents.iter().any(|a| a.kind == AgentKind::Pipeline) {
        return HashMap::new();
    }
    // Only the runs are read, not the order of the cards: their names don't matter.
    crate::agents::group::board(agents, |_| String::new()).runs
}

/// The order the list is in: by status, then tab, then pane. The Agents pane's cards have an
/// order of their own ([`board`](crate::agents::group::board())).
fn order(a: &Agent) -> (Status, usize, AgentKey) {
    (a.status, a.tab.unwrap_or(usize::MAX), a.pane)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::model::{Source, Team};
    use std::path::PathBuf;
    use std::time::Duration;

    fn key(n: u64) -> AgentKey {
        AgentKey::Pane(n)
    }

    /// A Claude Code agent in pane `pane` that has been quiet for a minute before `at`, with
    /// the status `reported` (so the poll's status is exactly that).
    fn probe(pane: u64, reported: Status, at: Instant) -> Probe {
        Probe {
            pane: key(pane),
            tab: Some(0),
            kind: AgentKind::CLAUDE,
            title: String::new(),
            mark: None,
            cwd: Some(PathBuf::from("/home/u/code/nex")),
            session_name: None,
            session_status: None,
            attention: false,
            last_output: at - Duration::from_secs(60),
            last_input: at - Duration::from_secs(60),
            source: Source::Local,
            reported: Some(reported),
            team: Team::default(),
        }
    }

    fn status_of(t: &Tracker, pane: u64) -> Status {
        t.agents().iter().find(|a| a.pane == key(pane)).unwrap().status
    }

    /// Each state is a phrase with its count, "need" agreeing with the count, zero states are
    /// left out, and the most urgent comes first whatever the order of the fields.
    #[test]
    fn counts_are_worded_in_the_singular_and_plural_most_urgent_first() {
        let all = Counts { needs_you: 2, done: 1, working: 3, idle: 4 };
        assert_eq!(
            all.parts(),
            vec![
                (Status::NeedsYou, "2 need you".to_string()),
                (Status::Done, "1 done".to_string()),
                (Status::Working, "3 working".to_string()),
                (Status::Idle, "4 idle".to_string()),
            ]
        );
        assert_eq!(all.summary(), "2 need you · 1 done · 3 working · 4 idle");
        assert_eq!(all.headline(), "2 need you");
        assert_eq!(all.total(), 10);

        let some = Counts { needs_you: 1, done: 0, working: 2, idle: 1 };
        assert_eq!(some.summary(), "1 needs you · 2 working · 1 idle");
        assert_eq!(some.headline(), "1 needs you");

        let calm = Counts { idle: 2, ..Counts::default() };
        assert_eq!(calm.parts(), vec![(Status::Idle, "2 idle".to_string())]);
        assert_eq!(calm.headline(), "2 idle", "the most urgent that there is");
    }

    /// With no agents the header and the narrow label say so in words of their own.
    #[test]
    fn no_agents_have_their_own_wording() {
        let none = Counts::default();
        assert!(none.parts().is_empty());
        assert_eq!(none.summary(), "No agents running");
        assert_eq!(none.headline(), "None running");
    }

    /// A poll that finds everything as it was keeps the list (the same generation); a
    /// status that changed gives a list no earlier one was.
    #[test]
    fn the_generation_changes_only_when_something_did() {
        let at = Instant::now();
        let mut t = Tracker::default();
        t.update(vec![probe(1, Status::Working, at)], at);
        let first = t.agents().generation();
        t.update(vec![probe(1, Status::Working, at)], at);
        assert_eq!(t.agents().generation(), first, "nothing changed");
        t.update(vec![probe(1, Status::NeedsYou, at)], at);
        let second = t.agents().generation();
        assert_ne!(second, first, "its status changed");
        t.update(vec![probe(1, Status::NeedsYou, at)], at);
        assert_eq!(t.agents().generation(), second);
    }

    /// A pipeline's status is the one the tracker worked out for its key; a key that isn't a
    /// pipeline's (an ordinary agent, or none at all) has none.
    #[test]
    fn a_pipelines_status_is_reported_for_its_key_only() {
        let at = Instant::now();
        let mut t = Tracker::default();
        let pipeline = Probe { kind: AgentKind::Pipeline, ..probe(1, Status::Working, at) };
        t.update(vec![pipeline, probe(2, Status::Idle, at)], at);
        assert_eq!(t.pipeline_status(key(1)), Some(Status::Working));
        assert_eq!(t.pipeline_status(key(2)), None, "an agent, not a pipeline");
        assert_eq!(t.pipeline_status(key(99)), None, "unknown");
        let pipeline = Probe { kind: AgentKind::Pipeline, ..probe(1, Status::Idle, at) };
        t.update(vec![pipeline, probe(2, Status::Idle, at)], at);
        assert_eq!(t.pipeline_status(key(1)), Some(Status::Idle), "as it stands now");
    }

    /// Two agents shown in one pane both finish, one of them looked at: only the other is
    /// listed as unseen there; another pane's unseen agent isn't, and looking at the pane
    /// empties it.
    #[test]
    fn unseen_in_lists_only_the_unseen_agents_of_a_pane() {
        use crate::agents::model::sub_key;
        let at = Instant::now();
        let mut t = Tracker::default();
        let sub_id = sub_key(key(1), "a");
        let sub = |reported| Probe { pane: sub_id, source: Source::Sub { lead: key(1), id: "a".into(), pane: Some(1) }, ..probe(1, reported, at) };
        let listed = |t: &Tracker, pane| t.unseen_in(pane).map(|a| a.pane).collect::<Vec<_>>();
        t.update(vec![probe(1, Status::Working, at), probe(2, Status::Working, at)], at);
        t.update(vec![probe(1, Status::Done, at), probe(2, Status::Done, at)], at);
        t.mark_seen(Some(1), at);
        assert!(listed(&t, 1).is_empty(), "pane 1's agent was looked at");
        t.mark_seen(None, at);
        t.update(vec![probe(1, Status::Idle, at), probe(2, Status::Done, at), sub(Status::Working)], at);
        t.update(vec![probe(1, Status::Idle, at), probe(2, Status::Done, at), sub(Status::Done)], at);
        assert_eq!(listed(&t, 1), vec![sub_id], "only the agent not yet looked at");
        assert_eq!(listed(&t, 2), vec![key(2)], "another pane's agent isn't listed");
        t.mark_seen(Some(1), at);
        assert!(listed(&t, 1).is_empty());
        assert_eq!(listed(&t, 2), vec![key(2)]);
    }

    /// An agent that starts needing you in a pane nobody is looking at lights that pane's
    /// tab and flags the window once; only looking at its own pane puts the tab out (the
    /// agent still needs you), and looking at nothing or at another pane doesn't.
    #[test]
    fn an_agent_that_needs_you_unseen_lights_its_pane_until_it_is_looked_at() {
        let at = Instant::now();
        let mut t = Tracker::default();
        t.update(vec![probe(1, Status::Working, at)], at);
        assert!(!t.wants_you(1) && !t.take_alerted());
        t.update(vec![probe(1, Status::NeedsYou, at)], at);
        assert!(t.wants_you(1));
        assert!(!t.wants_you(2), "another pane's tab stays dark");

        t.mark_seen(None, at);
        t.mark_seen(Some(2), at);
        assert!(t.wants_you(1), "looking elsewhere changes nothing");

        t.mark_seen(Some(1), at);
        assert!(!t.wants_you(1));
        assert_eq!(status_of(&t, 1), Status::NeedsYou, "it still does");
        assert!(t.take_alerted(), "the window was flagged, once");
        assert!(!t.take_alerted());
    }
}
