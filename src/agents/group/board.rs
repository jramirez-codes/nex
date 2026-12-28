//! The teams as the Agents pane lists them ([`board()`]): who is under whom, and the order of
//! it all. `groups`, built only for the tests, gives every team in one list instead.

use super::*;

/// The pane's sections, in order after Pipelines: standalone agents by status, Idle (and
/// the sleeping agents in it) last. An empty one is left out.
const SECTIONS: [Status; 4] = [Status::NeedsYou, Status::Working, Status::Done, Status::Idle];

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
    /// section by the agent's type, then by the name its card shows (`order`).
    pub sections: Vec<(Status, Vec<Arc<Group>>)>,
    /// Each pipeline's origin, by the pipeline's key.
    pub origins: HashMap<AgentKey, Origin>,
    /// How each pipeline's run stands ([`Group::run_status`] of the run as the lead of its
    /// stages), by its key, wherever it's listed: its badge and its tab tile's.
    pub runs: HashMap<AgentKey, Status>,
}

/// `agents` as the pane lists them (see [`Board`]). `shown` gives the name an agent's card
/// shows, which its place in its section goes by.
pub fn board(agents: &[Arc<Agent>], shown: impl Fn(&Agent) -> String) -> Board {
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
            of.sort_by_cached_key(|g| card_key(&g.lead, &shown(&g.lead)));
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

/// `agents` (as the tracker sorted them) as teams, a pipeline too under the agent that
/// started it: each agent under the one that started it, when that one is listed too, and
/// teams sorted by their most urgent member. Only the tests use it, to check how teams are
/// made; the pane lists [`board()`].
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
