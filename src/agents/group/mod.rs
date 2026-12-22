//! Teams, and the board the Agents pane lists them on. A Claude Code / Codex agent that
//! started others (`nex-host spawn`, or sub-agents of its own) is a team of its helpers,
//! each helper's own helpers under it; a pipeline is a team of its stages. Everything else
//! (an agent nobody started, whose helpers are gone) is a team of one.
//!
//! [`board`] sorts the teams for the pane: Pipelines first, newest run first, never moving
//! between sections: each run started from a shell as the lead of its own team, and each
//! agent that started runs as the lead of a team holding them (agent, run, its stages, what
//! they started), listed there only, not again by its status. The other teams are in
//! sections by status after it ([`SECTIONS`]), Idle last. A team's status is its most urgent member's,
//! so a helper that needs you brings its whole team up to Needs You. Inside a team, helpers
//! are ordered like the sections are (the ones that need you, then done, working and idle,
//! each in the order they started, a helper's own helpers under it, sorted among
//! themselves). A pipeline's stages keep the pipeline's order in its step bar
//! ([`Group::steps`]): only the agents of one step change places.
//!
//! Teams share the tracker's agents (`Arc`) rather than copying them, and are themselves
//! shared (`Arc<Group>`): the view makes them once per change of the list, not per frame.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::model::{Agent, AgentKey, AgentKind, Status};

/// The pane's sections, in order after Pipelines: standalone agents by status, Idle (and
/// the sleeping agents in it) last. An empty one is left out.
pub const SECTIONS: [Status; 4] = [Status::NeedsYou, Status::Working, Status::Done, Status::Idle];

/// Where a pipeline came from: the agent that started it (`nex-host pipe` run by an agent,
/// most are), or a shell (nothing listed started it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Shell,
    Agent { pane: AgentKey, name: String },
}

/// The agents as the pane lists them: Pipelines (each run from a shell, its stages and what
/// they started as its team, and each agent that started runs, its runs nested in its team),
/// then the other agents' teams by status ([`SECTIONS`]).
#[derive(Clone, Debug, Default)]
pub struct Board {
    /// The Pipelines section, newest run first: each run from a shell (the lead of its own
    /// team), and each agent that started runs (the lead of a team holding them).
    pub pipelines: Vec<Arc<Group>>,
    /// The other teams, by section in [`SECTIONS`]' order, empty sections left out; within a
    /// section by tab, then pane.
    pub sections: Vec<(Status, Vec<Arc<Group>>)>,
    /// Each pipeline's origin, by the pipeline's key.
    pub origins: HashMap<AgentKey, Origin>,
    /// How each pipeline's run stands ([`Group::run_status`] of the run as the lead of its
    /// stages), by its key, wherever it's listed: its badge and its tab tile's.
    pub runs: HashMap<AgentKey, Status>,
}

/// `agents` (as the tracker sorted them) as the pane lists them (see [`Board`]).
pub fn board(agents: &[Arc<Agent>]) -> Board {
    let by_key: HashMap<AgentKey, &Arc<Agent>> = agents.iter().map(|a| (a.pane, a)).collect();
    let parent = |a: &Agent| a.team.parent.filter(|p| *p != a.pane && by_key.contains_key(p));
    // A run an agent started is in that agent's team, as main had it; one from a shell
    // leads its own.
    let children = children_of(agents, &parent, |_| true);

    let mut placed: HashSet<AgentKey> = HashSet::new();
    let mut pipelines: Vec<Arc<Group>> = Vec::new();
    let mut teams = Vec::new();
    for a in agents.iter().filter(|a| parent(a).is_none()) {
        let g = team(&children, a, &mut placed);
        if g.is_pipeline() || g.members.iter().any(|m| m.agent.kind == AgentKind::Pipeline) {
            pipelines.push(g);
        } else {
            teams.push(g);
        }
    }
    // Newest run first: an agent's team by its newest run.
    let newest = |g: &Group| {
        let runs = std::iter::once(&g.lead).chain(g.members.iter().map(|m| &m.agent)).filter(|a| a.kind == AgentKind::Pipeline);
        runs.map(|a| a.team.started).max().unwrap_or(0)
    };
    pipelines.sort_by_key(|g| (std::cmp::Reverse(newest(g)), g.lead.pane));
    // Anything left was in a loop of parents (which nex-host never makes): on its own.
    for a in agents {
        if !placed.contains(&a.pane) {
            teams.push(team(&children, a, &mut placed));
        }
    }
    let sections = SECTIONS
        .into_iter()
        .filter_map(|status| {
            let mut of: Vec<Arc<Group>> = teams.iter().filter(|g| g.lead.status == status).cloned().collect();
            of.sort_by_key(|g| (g.lead.tab.unwrap_or(usize::MAX), g.lead.pane));
            (!of.is_empty()).then_some((status, of))
        })
        .collect();

    let mut origins = HashMap::new();
    let mut runs = HashMap::new();
    for a in agents.iter().filter(|a| a.kind == AgentKind::Pipeline) {
        runs.insert(a.pane, team(&children, a, &mut HashSet::new()).run_status());
        let origin = match parent(a).and_then(|p| by_key.get(&p)) {
            Some(p) => Origin::Agent { pane: p.pane, name: p.label() },
            None => Origin::Shell,
        };
        origins.insert(a.pane, origin);
    }
    Board { pipelines, sections, origins, runs }
}

/// Each listed agent's helpers (those `keep` lets through), by the key of the agent that
/// started them, each level by status and then in the order they started.
fn children_of<'a>(
    agents: &'a [Arc<Agent>],
    parent: &dyn Fn(&Agent) -> Option<AgentKey>,
    keep: impl Fn(&Agent) -> bool,
) -> HashMap<AgentKey, Vec<&'a Arc<Agent>>> {
    let mut children: HashMap<AgentKey, Vec<&Arc<Agent>>> = HashMap::new();
    for a in agents.iter().filter(|a| keep(a)) {
        if let Some(p) = parent(a) {
            children.entry(p).or_default().push(a);
        }
    }
    for kids in children.values_mut() {
        kids.sort_by_key(|a| (a.status, a.team.started, a.pane));
    }
    children
}

/// The team led by `lead`: its helpers depth first, and the status its most urgent member
/// gives it. What `placed` already holds isn't taken again.
fn team(children: &HashMap<AgentKey, Vec<&Arc<Agent>>>, lead: &Arc<Agent>, placed: &mut HashSet<AgentKey>) -> Arc<Group> {
    placed.insert(lead.pane);
    let mut members = Vec::new();
    // Depth first, so a helper's own helpers come right after it.
    // Each with whether it's under a pipeline (the pipeline itself included): an agent's
    // card says its own status, not its runs'.
    let mut piped_members = HashSet::new();
    // An agent's helpers come before the runs it started; under a pipeline, in its order.
    let kids = |of: &Arc<Agent>, piped: bool| -> Vec<&Arc<Agent>> {
        let mut k: Vec<&Arc<Agent>> = children.get(&of.pane).map(|k| k.to_vec()).unwrap_or_default();
        if !piped && of.kind != AgentKind::Pipeline {
            k.sort_by_key(|a| a.kind == AgentKind::Pipeline);
        }
        k
    };
    let mut stack: Vec<(&Arc<Agent>, usize, bool)> = kids(lead, false).into_iter().rev().map(|a| (a, 1, a.kind == AgentKind::Pipeline)).collect();
    while let Some((a, depth, piped)) = stack.pop() {
        if !placed.insert(a.pane) {
            continue;
        }
        if piped {
            piped_members.insert(a.pane);
        }
        members.push(Member { agent: Arc::clone(a), depth });
        stack.extend(kids(a, piped).into_iter().rev().map(|c| (c, depth + 1, piped || c.kind == AgentKind::Pipeline)));
    }
    // A pipeline's own state is its runner's printing; its stages' is what matters (a
    // pipeline nested in a team too).
    // A sub-agent only keeps its team working (its finishing isn't the team's: its
    // agent says when that is done).
    let counts = |a: &Agent| (a.kind != AgentKind::Pipeline || !children.contains_key(&a.pane)) && (!a.team.sub || a.status == Status::Working);
    let own = |a: &Agent| lead.kind == AgentKind::Pipeline || !piped_members.contains(&a.pane);
    let status = members
        .iter()
        .map(|m| &*m.agent)
        .filter(|a| own(a) && counts(a))
        .map(|a| a.status)
        .chain(counts(lead).then_some(lead.status))
        .min()
        .unwrap_or(lead.status);
    let lead = if status == lead.status { Arc::clone(lead) } else { Arc::new(Agent { status, ..Agent::clone(lead) }) };
    Arc::new(Group { lead, members })
}

/// One helper in a team, and how far down the tree it is (1: started by the team's lead).
#[derive(Clone, Debug)]
pub struct Member {
    pub agent: Arc<Agent>,
    pub depth: usize,
}

/// A card: an agent with the helpers it started, if any.
#[derive(Clone, Debug)]
pub struct Group {
    /// The lead (or pipeline) with `status` set to the team's: its most urgent member's.
    /// The tracker's own when that's its status already.
    pub lead: Arc<Agent>,
    /// Its helpers, depth first, each level by status and then in the order they started.
    pub members: Vec<Member>,
}

impl Group {
    #[cfg(test)]
    pub fn key(&self) -> AgentKey {
        self.lead.pane
    }

    /// How a pipeline's run stands now: one of its stages (or what they started) needing
    /// you, else one at work, wins over the team's status, whose unseen Done (a stage that
    /// finished) would otherwise say done while the others still work. The Agents pane's
    /// badge for the run, and its tab tile's.
    pub fn run_status(&self) -> Status {
        let members = || self.members.iter().map(|m| m.agent.status);
        if members().any(|s| s == Status::NeedsYou) {
            Status::NeedsYou
        } else if members().any(|s| s == Status::Working) {
            Status::Working
        } else {
            self.lead.status
        }
    }

    #[cfg(test)]
    pub fn is_team(&self) -> bool {
        !self.members.is_empty()
    }

    /// A pipeline's stages run in order: they're drawn as steps.
    pub fn is_pipeline(&self) -> bool {
        self.lead.kind == AgentKind::Pipeline
    }

    /// The helpers the lead started itself (what the collapsed card's capsules show).
    pub fn direct(&self) -> impl Iterator<Item = &Member> {
        self.members.iter().filter(|m| m.depth == 1)
    }

    /// Each member's place in the open card's tree, in `members`' order. A member hangs off
    /// the agent that started it by a connector, a step further in: a sub-agent, a helper
    /// `nex-host spawn` started (on this machine or an ssh host, whatever its status), and
    /// everything under a pipeline at any depth (its stages, what they started, a pipeline a
    /// stage ran). A pipeline an agent ran (with no pipeline above it) sits at its agent's
    /// level with no connector, as on main: only what's under it hangs off it.
    pub fn branches(&self) -> Vec<Branch> {
        let mut out: Vec<Branch> = Vec::with_capacity(self.members.len());
        // The members above the current one, by depth.
        let mut path: Vec<usize> = Vec::new();
        for (i, m) in self.members.iter().enumerate() {
            path.truncate(m.depth.saturating_sub(1));
            let parent = path.last().copied().filter(|_| path.len() + 1 == m.depth);
            let is_pipe = |a: &Agent| a.kind == AgentKind::Pipeline;
            let piped = self.is_pipeline() || path.iter().any(|&j| is_pipe(&self.members[j].agent));
            let (level, linked) = match parent.map(|j| out[j].level) {
                above if is_pipe(&m.agent) && !piped => (above.unwrap_or(0), false),
                above => (above.map_or(1, |l| l + 1), true),
            };
            out.push(Branch { parent, level, linked, last: true });
            path.push(i);
        }
        // A connector ends (`└`) at the last one hanging off the same parent.
        for i in 0..out.len() {
            if out[i].linked {
                let p = out[i].parent;
                let depth = self.members[i].depth;
                let after = self.members[i + 1..].iter().zip(&out[i + 1..]).take_while(|(n, _)| n.depth >= depth);
                out[i].last = !after.filter(|(n, b)| n.depth == depth && b.linked && b.parent == p).any(|_| true);
            }
        }
        out
    }

    /// A pipeline's steps in its order, each its stages (not their sub-agents) in order:
    /// `[[plan], [build, build-2, build-3], [merge]]`. Agents of one step ([`step_of`]) are
    /// together even when one started after the next step's. Empty for anything else.
    pub fn steps(&self) -> Vec<Vec<Arc<Agent>>> {
        if !self.is_pipeline() {
            return Vec::new();
        }
        let mut out: Vec<Vec<Arc<Agent>>> = Vec::new();
        for a in by_step(self.direct().filter(|m| !m.agent.team.sub).map(|m| &m.agent).collect()) {
            match out.last_mut() {
                Some(run) if step_of(&run[0]) == step_of(a) => run.push(Arc::clone(a)),
                _ => out.push(vec![Arc::clone(a)]),
            }
        }
        out
    }
}

impl AsRef<Group> for Group {
    fn as_ref(&self) -> &Group {
        self
    }
}

/// A member's place in the open card's tree ([`Group::branches`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    /// The member that started it, by index in `members`; `None` for the card's lead.
    pub parent: Option<usize>,
    /// How many steps in its row is (before the view's indent cap).
    pub level: usize,
    /// It hangs off its parent by a connector (a sub-agent, or anything under a pipeline).
    pub linked: bool,
    /// No connector to the same parent comes after it: its line ends here (`└`, not `├`).
    pub last: bool,
}

/// A session name without the number `nex-host` gives a second agent of the same name, and
/// that number: `build-2` -> (`build`, 2).
pub fn numbered(name: &str) -> (&str, Option<u32>) {
    match name.rsplit_once('-') {
        Some((stem, n)) if !stem.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (stem, n.parse().ok()),
        _ => (name, None),
    }
}

/// The step of a pipeline a stage's agent belongs to: its role, else its session name
/// (its name without one) without its number, so `build` and `build-2` are one step.
pub fn step_of(a: &Agent) -> &str {
    match a.team.role.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(role) => role,
        // Its name is its task while its title says one: then its kind.
        None => {
            numbered(match a.session.as_deref().filter(|s| !s.is_empty()) {
                Some(session) => session,
                None if a.task.is_none() => &a.name,
                None => a.kind.process(),
            })
            .0
        }
    }
}

/// A pipeline's `stages` (by status, as in [`Group::members`]) in the pipeline's order: the
/// steps in the order their first agent started, so a builder started after the merge
/// stage is still among the builders, and each step's agents in the order given.
fn by_step(mut stages: Vec<&Arc<Agent>>) -> Vec<&Arc<Agent>> {
    let mut first: HashMap<&str, (u64, AgentKey)> = HashMap::new();
    for a in &stages {
        let at = (a.team.started, a.pane);
        first.entry(step_of(a)).and_modify(|f| *f = (*f).min(at)).or_insert(at);
    }
    stages.sort_by_key(|a| first[step_of(a)]);
    stages
}

/// `agents` (as the tracker sorted them) as teams, a pipeline too under the agent that
/// started it: each agent under the one that started it, when that one is listed too, and
/// teams sorted by their most urgent member. The tracker's view of which team needs you;
/// the pane lists [`board`].
#[cfg(test)]
pub fn groups(agents: &[Arc<Agent>]) -> Vec<Arc<Group>> {
    let keys: HashSet<AgentKey> = agents.iter().map(|a| a.pane).collect();
    let parent = |a: &Agent| a.team.parent.filter(|p| *p != a.pane && keys.contains(p));
    let children = children_of(agents, &parent, |_| true);
    let mut placed: HashSet<AgentKey> = HashSet::new();
    let mut out: Vec<Arc<Group>> = agents.iter().filter(|a| parent(a).is_none()).map(|a| team(&children, a, &mut placed)).collect();
    // Anything left was in a loop of parents (which nex-host never makes): on its own.
    for a in agents {
        if !placed.contains(&a.pane) {
            out.push(team(&children, a, &mut placed));
        }
    }
    out.sort_by_key(|g| (g.lead.status, g.lead.tab.unwrap_or(usize::MAX), g.lead.pane));
    out
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::agents::model::{Source, Status, Team};

    type Shape = Vec<(u64, Status, Vec<(u64, usize)>)>;

    fn key(n: u64) -> AgentKey {
        AgentKey::Pane(n)
    }

    fn num(k: AgentKey) -> u64 {
        k.pane().expect("a pane's key")
    }

    fn agent(pane: u64, status: Status, parent: Option<u64>, started: u64) -> Agent {
        Agent {
            pane: key(pane),
            tab: None,
            kind: AgentKind::CLAUDE,
            name: format!("a{pane}"),
            task: None,
            session: None,
            mark: None,
            cwd: None,
            status,
            since: Instant::now(),
            finished: Instant::now(),
            source: Source::Local,
            team: Team { parent: parent.map(key), role: None, started, sub: false },
        }
    }

    /// The cards of `agents`, each wrapped as the tracker hands them out.
    fn groups(agents: &[Agent]) -> Vec<Arc<Group>> {
        let shared: Vec<Arc<Agent>> = agents.iter().cloned().map(Arc::new).collect();
        super::groups(&shared)
    }

    fn shape(groups: &[Arc<Group>]) -> Shape {
        groups.iter().map(|g| (num(g.key()), g.lead.status, g.members.iter().map(|m| (num(m.agent.pane), m.depth)).collect())).collect()
    }

    #[test]
    fn helpers_go_under_their_lead_in_the_order_they_started() {
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            agent(2, Status::Idle, Some(1), 20),
            agent(3, Status::Idle, Some(1), 10),
            agent(4, Status::Idle, Some(3), 30),
            agent(5, Status::Idle, None, 0),
        ];
        assert_eq!(shape(&groups(&agents)), vec![(1, Status::Idle, vec![(3, 1), (4, 2), (2, 1)]), (5, Status::Idle, vec![])]);
        let g = &groups(&agents)[0];
        assert!(g.is_team() && !g.is_pipeline());
        assert_eq!(g.direct().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), vec![3, 2]);
    }

    #[test]
    fn helpers_are_ordered_by_status_then_by_start() {
        let lead = agent(1, Status::Idle, None, 0);
        let helpers = |second: Status| {
            vec![
                lead.clone(),
                agent(2, Status::Working, Some(1), 10),
                agent(3, second, Some(1), 20),
                agent(4, Status::Idle, Some(1), 5),
                agent(5, Status::Working, Some(1), 30),
                // 3's own helpers stay under it, sorted among themselves.
                agent(6, Status::Idle, Some(3), 40),
                agent(7, Status::NeedsYou, Some(3), 50),
            ]
        };
        let order = |agents: &[Agent]| groups(agents)[0].members.iter().map(|m| (num(m.agent.pane), m.depth)).collect::<Vec<_>>();
        assert_eq!(order(&helpers(Status::Working)), [(2, 1), (3, 1), (7, 2), (6, 2), (5, 1), (4, 1)], "working ones in start order, idle last");
        // 3 finishes: above the ones still working, its helpers with it.
        assert_eq!(order(&helpers(Status::Done)), [(3, 1), (7, 2), (6, 2), (2, 1), (5, 1), (4, 1)]);
        assert_eq!(order(&helpers(Status::NeedsYou))[0], (3, 1));
        assert_eq!(order(&helpers(Status::Idle)), [(2, 1), (5, 1), (4, 1), (3, 1), (7, 2), (6, 2)]);
        // The card itself is where its most urgent member puts it, as before.
        assert_eq!(groups(&helpers(Status::Done))[0].lead.status, Status::NeedsYou);
    }

    fn board(agents: &[Agent]) -> Board {
        let shared: Vec<Arc<Agent>> = agents.iter().cloned().map(Arc::new).collect();
        super::board(&shared)
    }

    fn pipe(pane: u64, parent: Option<u64>, started: u64) -> Agent {
        Agent { kind: AgentKind::Pipeline, ..agent(pane, Status::Working, parent, started) }
    }

    fn stage(pane: u64, parent: u64, started: u64) -> Agent {
        let mut a = agent(pane, Status::Idle, Some(parent), started);
        a.team.role = Some(format!("s{pane}"));
        a
    }

    /// A stage of pipeline `parent` named `name` (its role `role`, when it has one).
    fn named(pane: u64, parent: u64, name: &str, role: Option<&str>, started: u64) -> Agent {
        let mut a = agent(pane, Status::Working, Some(parent), started);
        a.name = name.into();
        a.team.role = role.map(Into::into);
        a
    }

    fn panes(groups: &[Arc<Group>]) -> Vec<u64> {
        groups.iter().map(|g| num(g.key())).collect()
    }

    /// An agent that started a run is listed once, in Pipelines, its run nested under it
    /// (agent, run, stages), as main had it; its card says its own status, not its run's.
    #[test]
    fn a_pipeline_an_agent_started_is_nested_under_it_in_pipelines() {
        let mut agents = vec![agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), agent(4, Status::Working, Some(1), 5)];
        agents[2].status = Status::NeedsYou;
        let b = board(&agents);
        assert_eq!(panes(&b.pipelines), [1]);
        let (_, _, members) = &shape(&b.pipelines)[0];
        assert!(members.contains(&(2, 1)) && members.contains(&(3, 2)) && members.contains(&(4, 1)), "{members:?}");
        assert_eq!(b.pipelines[0].lead.status, Status::Working, "its own team's (its helper's), not its run's Needs you");
        assert_eq!(b.origins[&key(2)], Origin::Agent { pane: key(1), name: "a1".into() });
        assert!(b.sections.is_empty(), "not listed again by its status");
    }

    #[test]
    fn a_pipeline_nobody_listed_started_is_from_a_shell() {
        let b = board(&[pipe(2, Some(77), 10), pipe(3, None, 20), pipe(4, Some(4), 30)]);
        assert!(b.origins.values().all(|o| *o == Origin::Shell), "{:?}", b.origins);
        assert_eq!(panes(&b.pipelines).len(), 3, "each its own card");
        assert!(b.sections.is_empty());
    }

    #[test]
    fn a_pipeline_a_stage_started_is_a_pipeline_of_its_own() {
        let b = board(&[pipe(1, None, 0), stage(2, 1, 10), pipe(3, Some(2), 20), stage(4, 3, 30)]);
        assert_eq!(shape(&b.pipelines), vec![(1, Status::Idle, vec![(2, 1), (3, 2), (4, 3)])], "nested under its stage");
        assert_eq!(b.origins[&key(3)], Origin::Agent { pane: key(2), name: "a2".into() });
        assert!(b.sections.is_empty());
    }

    #[test]
    fn pipelines_are_newest_first_and_stay_put_when_their_status_changes() {
        let mut agents = vec![pipe(1, None, 10), pipe(2, None, 30), pipe(3, None, 20), pipe(4, None, 30)];
        assert_eq!(panes(&board(&agents).pipelines), [2, 4, 3, 1]);
        agents[0].status = Status::NeedsYou;
        agents[1].status = Status::Done;
        assert_eq!(panes(&board(&agents).pipelines), [2, 4, 3, 1]);
    }

    #[test]
    fn an_agent_with_runs_is_placed_by_its_newest_run() {
        let b = board(&[agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), pipe(3, Some(1), 30), pipe(5, None, 20)]);
        assert_eq!(panes(&b.pipelines), [1, 5]);
    }

    #[test]
    fn sections_are_by_status_and_ordered_by_tab_then_pane() {
        let at = |pane, status, tab: Option<usize>| Agent { tab, ..agent(pane, status, None, 0) };
        let agents = vec![
            at(1, Status::Done, Some(0)),
            at(2, Status::Idle, None),
            at(3, Status::Idle, Some(2)),
            at(4, Status::NeedsYou, Some(1)),
            at(5, Status::Idle, Some(2)),
            at(6, Status::Idle, Some(1)),
        ];
        let b = board(&agents);
        let got: Vec<(Status, Vec<u64>)> = b.sections.iter().map(|(s, g)| (*s, panes(g))).collect();
        assert_eq!(
            got,
            vec![(Status::NeedsYou, vec![4]), (Status::Done, vec![1]), (Status::Idle, vec![6, 3, 5, 2])],
            "no Working section; Idle last"
        );
        assert!(board(&[]).sections.is_empty() && board(&[]).pipelines.is_empty());
    }

    #[test]
    fn a_pipelines_steps_keep_their_order_whatever_their_agents_are_doing() {
        let stages =
            |a: &[Agent]| -> Vec<Vec<u64>> { board(a).pipelines[0].steps().iter().map(|s| s.iter().map(|a| num(a.pane)).collect()).collect() };
        let agents = vec![
            pipe(1, None, 0),
            named(2, 1, "plan", Some("plan"), 10),
            named(3, 1, "build", Some("build"), 20),
            named(4, 1, "merge", Some("merge"), 30),
            // A builder started after the merge stage is still among the builders.
            Agent { status: Status::Done, ..named(5, 1, "build-2", Some("build"), 40) },
            // Without a role, the session's name without its number says the step.
            named(6, 1, "build-3", None, 50),
        ];
        assert_eq!(stages(&agents), vec![vec![2], vec![5, 3, 6], vec![4]], "the builders by status");
        let g = &board(&agents).pipelines[0];
        assert_eq!(g.members.iter().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), [5, 2, 3, 4, 6], "the list is by status");
        // Sub-agents of a stage aren't steps, and a plain agent has none.
        let mut more = agents.clone();
        more.push(sub(7, Status::Working, 3, 15));
        assert_eq!(stages(&more), vec![vec![2], vec![5, 3, 6], vec![4]]);
        assert!(groups(&more[..1]).iter().all(|g| g.steps().is_empty()));
        assert!(groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 1)])[0].steps().is_empty());
    }

    #[test]
    fn a_team_takes_its_most_urgent_members_status_and_sorts_by_it() {
        let agents = vec![agent(9, Status::Working, None, 0), agent(1, Status::Idle, None, 0), agent(2, Status::NeedsYou, Some(1), 0)];
        let g = groups(&agents);
        assert_eq!(shape(&g), vec![(1, Status::NeedsYou, vec![(2, 1)]), (9, Status::Working, vec![])]);
    }

    #[test]
    fn a_pipelines_status_is_its_stages() {
        let mut pipe = agent(1, Status::Working, None, 0);
        pipe.kind = AgentKind::Pipeline;
        let g = groups(&[pipe.clone(), agent(2, Status::Idle, Some(1), 0)]);
        assert_eq!(g[0].lead.status, Status::Idle, "not the runner printing");
        assert!(g[0].is_pipeline());
        assert_eq!(groups(&[pipe])[0].lead.status, Status::Working, "on its own it's its own");
    }

    fn sub(pane: u64, status: Status, parent: u64, started: u64) -> Agent {
        let mut a = agent(pane, status, Some(parent), started);
        a.team.sub = true;
        a.team.role = Some("Explore".into());
        a
    }

    #[test]
    fn sub_agents_are_in_their_agents_card() {
        let agents = vec![agent(1, Status::Idle, None, 0), sub(2, Status::Working, 1, 10), sub(3, Status::Done, 1, 20)];
        let g = groups(&agents);
        assert_eq!(shape(&g), vec![(1, Status::Working, vec![(3, 1), (2, 1)])], "a background sub-agent keeps its agent working");

        // One that finished doesn't make its agent's card done.
        let g = groups(&[agent(1, Status::Working, None, 0), sub(3, Status::Done, 1, 20)]);
        assert_eq!(g[0].lead.status, Status::Working);
        let g = groups(&[agent(1, Status::Idle, None, 0), sub(3, Status::Done, 1, 20), agent(4, Status::Idle, Some(1), 5)]);
        assert_eq!(g[0].lead.status, Status::Idle);
    }

    #[test]
    fn a_stages_sub_agents_sit_under_it_not_among_the_steps() {
        let agents = vec![pipe(1, None, 0), stage(2, 1, 10), stage(3, 1, 20), sub(4, Status::Working, 2, 15), sub(5, Status::Working, 2, 16)];
        let g = groups(&agents);
        assert_eq!(shape(&g), vec![(1, Status::Working, vec![(2, 1), (4, 2), (5, 2), (3, 1)])]);
        let steps: Vec<u64> = g[0].steps().iter().flatten().map(|a| num(a.pane)).collect();
        assert_eq!(steps, [2, 3]);
    }

    /// Each member's row as text, with its pane: two spaces a level, then `├`/`└` for its
    /// connector or `·` for none.
    fn tree(g: &Group) -> Vec<(u64, String)> {
        let glyph = |b: &Branch| {
            if !b.linked {
                '·'
            } else if b.last {
                '└'
            } else {
                '├'
            }
        };
        g.members.iter().zip(g.branches()).map(|(m, b)| (num(m.agent.pane), format!("{}{}", "  ".repeat(b.level), glyph(&b)))).collect()
    }

    fn want(rows: &[(u64, &str)]) -> Vec<(u64, String)> {
        rows.iter().map(|&(p, s)| (p, s.to_string())).collect()
    }

    #[test]
    fn a_pipelines_stages_and_their_sub_agents_hang_off_their_parent() {
        let agents = vec![pipe(1, None, 0), stage(2, 1, 10), stage(3, 1, 20), sub(4, Status::Working, 2, 15), sub(5, Status::Working, 2, 16)];
        let g = groups(&agents);
        assert_eq!(tree(&g[0]), want(&[(2, "  ├"), (4, "    ├"), (5, "    └"), (3, "  └")]));
        assert_eq!(g[0].branches()[1].parent, Some(0));
    }

    #[test]
    fn a_pipeline_an_agent_ran_sits_at_its_level_and_one_a_stage_ran_hangs_off_it() {
        // A lead with a plain helper, a sub-agent, and a pipeline whose build stage runs a
        // pipeline of its own (with a stage that spawned a helper) and a sub-agent.
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            agent(2, Status::Idle, Some(1), 10),
            pipe(3, Some(1), 20),
            stage(4, 3, 30),
            pipe(5, Some(4), 40),
            stage(6, 5, 50),
            agent(7, Status::Idle, Some(6), 60),
            stage(8, 5, 70),
            sub(9, Status::Idle, 4, 80),
            stage(10, 3, 90),
            sub(11, Status::Idle, 1, 100),
        ];
        let g = groups(&agents);
        assert_eq!(g.len(), 1);
        // The lead's helpers first, each on a connector (its `nex-host` helper and its
        // sub-agent), then its pipeline, flush with no connector as on main, its stages
        // hanging off it, and the pipeline a stage ran and the helper its stage spawned
        // hanging off that stage.
        let rows = [
            (2, "  ├"),
            (11, "  └"),
            (3, "·"),
            (4, "  ├"),
            (5, "    ├"),
            (6, "      ├"),
            (7, "        └"),
            (8, "      └"),
            (9, "    └"),
            (10, "  └"),
        ];
        assert_eq!(tree(&g[0]), want(&rows));
    }

    #[test]
    fn what_a_stage_spawned_hangs_off_it_at_every_depth() {
        // The feature pipeline an agent ran: build-2 spawned part-1 and part-2 with
        // `nex-host spawn`, and part-1 a helper with one of its own (three levels under
        // the stage).
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            pipe(2, Some(1), 10),
            stage(3, 2, 20),
            stage(4, 2, 30),
            agent(5, Status::Idle, Some(4), 40),
            agent(6, Status::Idle, Some(4), 50),
            agent(7, Status::Idle, Some(5), 60),
            agent(8, Status::Idle, Some(7), 70),
            stage(9, 2, 80),
        ];
        let g = groups(&agents);
        let rows = [(2, "·"), (3, "  ├"), (4, "  ├"), (5, "    ├"), (7, "      └"), (8, "        └"), (6, "    └"), (9, "  └")];
        assert_eq!(tree(&g[0]), want(&rows));
        let b = g[0].branches();
        let at = |pane| g[0].members.iter().position(|m| m.agent.pane == key(pane)).unwrap();
        assert_eq!((b[at(5)].parent, b[at(6)].parent, b[at(8)].parent), (Some(at(4)), Some(at(4)), Some(at(7))));
        // The same on the pipeline's own card.
        let g = groups(&agents[1..]);
        assert_eq!(tree(&g[0]), want(&rows[1..]));
    }

    #[test]
    fn nex_host_helpers_hang_off_what_started_them_by_a_connector() {
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            agent(2, Status::Idle, Some(1), 10),
            agent(3, Status::Idle, Some(2), 20),
            agent(4, Status::Idle, Some(3), 30),
            agent(5, Status::Idle, Some(3), 40),
            sub(6, Status::Idle, 2, 50),
        ];
        let g = groups(&agents);
        assert_eq!(tree(&g[0]), want(&[(2, "  └"), (3, "    ├"), (4, "      ├"), (5, "      └"), (6, "    └")]));
        // A pipeline a helper ran sits at the helper's level, its stage hanging off it.
        let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), pipe(3, Some(2), 20), stage(4, 3, 30)]);
        assert_eq!(tree(&g[0]), want(&[(2, "  └"), (3, "  ·"), (4, "    └")]));
    }

    #[test]
    fn an_agents_helper_comes_first_on_a_connector_then_its_run_with_none() {
        // The run started first and is at work; the helper still comes first.
        let agents = vec![agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), agent(4, Status::Idle, Some(1), 30)];
        let g = groups(&agents);
        assert_eq!(g.len(), 1);
        assert_eq!(tree(&g[0]), want(&[(4, "  └"), (2, "·"), (3, "  └")]));
        let b = g[0].branches();
        let at = |pane| g[0].members.iter().position(|m| m.agent.pane == key(pane)).unwrap();
        // The helper hangs off the agent; the run doesn't; its stage hangs off the run.
        assert_eq!((b[at(4)].parent, b[at(4)].linked, b[at(4)].level), (None, true, 1));
        assert_eq!((b[at(2)].parent, b[at(2)].linked, b[at(2)].level), (None, false, 0));
        assert_eq!((b[at(3)].parent, b[at(3)].linked, b[at(3)].level), (Some(at(2)), true, 1));
        // On its own, a single agent's card has no tree.
        assert!(groups(&agents[..1])[0].branches().is_empty());
    }

    #[test]
    fn helpers_whose_lead_is_gone_and_loops_stand_alone() {
        let agents = vec![agent(2, Status::Idle, Some(77), 0), agent(3, Status::Idle, Some(4), 0), agent(4, Status::Idle, Some(3), 0)];
        let g = groups(&agents);
        assert_eq!(g.len(), 2, "{:?}", shape(&g));
        assert_eq!(g[0].key(), key(2));
        assert!(!g[0].is_team());
        assert_eq!(g[1].members.len(), 1, "the loop is broken once, not dropped");
    }

    /// A lone agent with two helpers: both a level in, on connectors off the card's lead (no
    /// parent member), the first with more to come after it, the second ending the line.
    #[test]
    fn two_helpers_of_a_lone_agent_are_linked_and_only_the_second_is_last() {
        let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), agent(3, Status::Idle, Some(1), 20)]);
        assert_eq!(g.len(), 1);
        let b = g[0].branches();
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].level, b[0].linked, b[0].last, b[0].parent), (1, true, false, None));
        assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (1, true, true, None));
    }

    /// A pipeline an agent ran, with none above it, sits at the agent's level on no connector;
    /// its stages hang off it a level deeper.
    #[test]
    fn a_pipeline_an_agent_ran_is_not_linked_and_its_stages_are_one_level_deeper() {
        let g = groups(&[agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), stage(4, 2, 30)]);
        assert_eq!(g.len(), 1);
        assert_eq!(panes_of_members(&g[0]), [2, 3, 4]);
        let b = g[0].branches();
        assert_eq!((b[0].level, b[0].linked, b[0].parent), (0, false, None), "the pipeline: at its agent's level, no connector");
        assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (1, true, false, Some(0)));
        assert_eq!((b[2].level, b[2].linked, b[2].last, b[2].parent), (1, true, true, Some(0)));
    }

    /// A helper of a helper is a level further in and ends its own line; what hangs off it
    /// doesn't change whether the outer helper is the last one: only a later sibling does.
    #[test]
    fn a_helpers_helper_is_a_level_deeper_and_leaves_the_outer_last_alone() {
        // Helper 2 has a helper (3) of its own and a later sibling (4).
        let g = groups(&[
            agent(1, Status::Idle, None, 0),
            agent(2, Status::Idle, Some(1), 10),
            agent(3, Status::Idle, Some(2), 20),
            agent(4, Status::Idle, Some(1), 30),
        ]);
        assert_eq!(panes_of_members(&g[0]), [2, 3, 4]);
        let b = g[0].branches();
        assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (2, true, true, Some(0)));
        assert!(!b[0].last, "helper 4 comes after helper 2");
        assert!(b[2].last);
        // Without the later sibling, helper 2 is last, however deep its own helper goes.
        let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), agent(3, Status::Idle, Some(2), 20)]);
        let b = g[0].branches();
        assert_eq!((b[0].level, b[0].last), (1, true));
        assert_eq!((b[1].level, b[1].last), (2, true));
    }

    fn panes_of_members(g: &Group) -> Vec<u64> {
        g.members.iter().map(|m| num(m.agent.pane)).collect()
    }

    /// Sub-agents aren't stages, even ones started right under the pipeline; the numbered
    /// agents of a step (`build`, `build-2`, `build-3`) are one step, even when one started
    /// after the next step's stage; a group that isn't a pipeline has no steps.
    #[test]
    fn steps_leave_out_sub_agents_and_gather_numbered_stages() {
        let agents = vec![
            pipe(1, None, 0),
            named(2, 1, "plan", None, 10),
            named(3, 1, "build", None, 20),
            named(4, 1, "merge", None, 30),
            named(5, 1, "build-2", None, 40),
            named(6, 1, "build-3", None, 50),
            sub(7, Status::Working, 3, 25),
            sub(8, Status::Working, 1, 35),
        ];
        let g = groups(&agents);
        assert_eq!(g.len(), 1);
        let steps: Vec<Vec<u64>> = g[0].steps().iter().map(|step| step.iter().map(|a| num(a.pane)).collect()).collect();
        assert_eq!(steps, [vec![2], vec![3, 5, 6], vec![4]]);

        let team = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10)]);
        assert!(team[0].is_team() && team[0].steps().is_empty());
    }
}
