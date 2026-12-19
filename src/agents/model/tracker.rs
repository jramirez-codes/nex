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
        !self.unseen.is_empty() && self.agents.iter().any(|a| self.unseen.contains(&a.pane) && a.shown_pane() == Some(pane))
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
/// ([`Group::run_status`](crate::agents::group::Group::run_status)), on the board where every
/// pipeline leads its own team, wherever it was started from.
fn pipeline_statuses(agents: &[Arc<Agent>]) -> HashMap<AgentKey, Status> {
    if !agents.iter().any(|a| a.kind == AgentKind::Pipeline) {
        return HashMap::new();
    }
    crate::agents::group::board(agents).pipelines.iter().map(|g| (g.key(), g.run_status())).collect()
}

/// The order the list is in: by status, then tab, then pane.
fn order(a: &Agent) -> (Status, usize, AgentKey) {
    (a.status, a.tab.unwrap_or(usize::MAX), a.pane)
}
