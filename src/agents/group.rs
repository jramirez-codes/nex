//! Teams: an agent on an ssh host that started others (`nex-host spawn`), a pipeline and
//! its stages, or a Claude Code / Codex agent running sub-agents, is shown as one card with
//! its helpers inside it. A sub-agent of a helper or stage sits under that one.
//!
//! A team sits in the section of its most urgent member, so a helper that needs you brings
//! the whole team up to Needs You. Inside, helpers are ordered like the sections are: the
//! ones that need you, then done, working and idle, each in the order they started (a
//! helper's own helpers under it, sorted among themselves). A helper changing state moves
//! its row and capsule (`motion` glides them), never the card: only the team's own status
//! does. The closed card's steps keep the pipeline's order ([`Group::strip`]): only the
//! agents of one step change places.
//! Everything else (local panes' agents, agents nobody started) is a team of one: a card as
//! before.
//!
//! Cards share the tracker's agents (`Arc`) rather than copying them, and are themselves
//! shared (`Arc<Group>`): the view makes them once per change of the list, not per frame.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::model::{Agent, AgentKey, AgentKind, Status};

/// The pane's sections, in order after Pipelines: standalone agents by status. An empty
/// one is left out.
pub const SECTIONS: [Status; 4] = [Status::NeedsYou, Status::Working, Status::Idle, Status::Done];

/// Where a pipeline came from: the agent that started it (`nex-host pipe` run by an agent,
/// most are), or a shell (nothing listed started it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Shell,
    Agent { pane: AgentKey, name: String },
}

/// The agents as the pane lists them: every pipeline run in Pipelines (its stages and what
/// they started as its team; a pipeline never moves between sections), then the standalone
/// agents' teams by status ([`SECTIONS`]). A pipeline isn't in the team of the agent that
/// started it: that agent lists it as a link instead ([`Board::runs`]).
#[derive(Clone, Debug, Default)]
pub struct Board {
    /// Every pipeline run (each the lead of its own team), newest first.
    pub pipelines: Vec<Arc<Group>>,
    /// The other teams, by section in [`SECTIONS`]' order, empty sections left out; within a
    /// section by tab, then pane.
    pub sections: Vec<(Status, Vec<Arc<Group>>)>,
    /// Each pipeline's origin, by the pipeline's key.
    pub origins: HashMap<AgentKey, Origin>,
    /// The pipelines each agent started (a team's lead or any member), by that agent's
    /// key, in [`Board::pipelines`]' order.
    pub runs: HashMap<AgentKey, Vec<AgentKey>>,
}

/// `agents` (as the tracker sorted them) as the pane lists them (see [`Board`]).
pub fn board(agents: &[Arc<Agent>]) -> Board {
    let _ = agents;
    Board::default()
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
    pub fn key(&self) -> AgentKey {
        self.lead.pane
    }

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

    /// How many sub-agents the member with card `pane` is running (or just finished): the
    /// badge on its capsule.
    pub fn subs_of(&self, pane: AgentKey) -> usize {
        self.members.iter().position(|m| m.agent.pane == pane).map_or(0, |i| self.under(i).filter(|m| m.agent.team.sub).count())
    }

    /// Member `i`'s own helpers: the members right after it, deeper down.
    pub fn under(&self, i: usize) -> impl Iterator<Item = &Member> {
        let depth = self.members[i].depth;
        self.members[i + 1..].iter().take_while(move |m| m.depth > depth).filter(move |m| m.depth == depth + 1)
    }

    /// Each member's place in the open card's tree, in `members`' order. A sub-agent hangs
    /// off the agent running it by a connector, a step further in, and so does everything
    /// under a pipeline at any depth: its stages, the helpers a stage started (`nex-host
    /// spawn` or a sub-agent), theirs, and a pipeline a stage ran. A pipeline an agent ran
    /// sits at its agent's level, with no connector (only what's under it hangs off it), and
    /// so does a plain helper with no pipeline above it: at the lead's level, or a step in
    /// under a helper.
    pub fn branches(&self) -> Vec<Branch> {
        let mut out: Vec<Branch> = Vec::with_capacity(self.members.len());
        // The members above the current one, by depth.
        let mut path: Vec<usize> = Vec::new();
        for (i, m) in self.members.iter().enumerate() {
            path.truncate(m.depth.saturating_sub(1));
            let parent = path.last().copied().filter(|_| path.len() + 1 == m.depth);
            let is_pipe = |a: &Agent| a.kind == AgentKind::Pipeline;
            // Anywhere under a pipeline (its stages, what they started, and so on down).
            let piped = self.is_pipeline() || path.iter().any(|&j| is_pipe(&self.members[j].agent));
            let linked = m.agent.team.sub || piped;
            let level = match (parent.map(|j| out[j].level), linked, is_pipe(&m.agent)) {
                (above, true, _) => above.map_or(1, |l| l + 1),
                (above, false, true) => above.unwrap_or(0),
                (above, false, false) => above.map_or(0, |l| l + 1),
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
    /// `[[plan], [build, build-2, build-3], [merge]]`. Empty for anything else.
    pub fn steps(&self) -> Vec<Vec<Arc<Agent>>> {
        Vec::new()
    }

    /// The closed card's capsule row: the lead's helpers (by status, as in `members`), with
    /// a pipeline among them opened into its stages (its name first). Stages stay in the
    /// pipeline's order whatever their status ([`by_step`]). Owned (it shares the agents), so
    /// the view can keep it for as long as the card.
    pub fn strip(&self) -> Vec<Step> {
        if self.is_pipeline() {
            return by_step(self.direct().map(|m| &m.agent).collect()).into_iter().map(|a| Step::Stage(Arc::clone(a))).collect();
        }
        let mut out = Vec::new();
        for (i, m) in self.members.iter().enumerate().filter(|(_, m)| m.depth == 1) {
            let stages: Vec<&Arc<Agent>> = self.under(i).filter(|s| !s.agent.team.sub).map(|s| &s.agent).collect();
            if m.agent.kind == AgentKind::Pipeline && !stages.is_empty() {
                out.push(Step::Heading(m.agent.name.as_str().into()));
                out.extend(by_step(stages).into_iter().map(|a| Step::Stage(Arc::clone(a))));
            } else {
                out.push(Step::Helper(Arc::clone(&m.agent)));
            }
        }
        out
    }

    /// The size the card's header gives: `2 stages` for a pipeline, else its helpers,
    /// pipelines and sub-agents (a nested pipeline counted once, not as its stages; a
    /// helper's or stage's sub-agents are on its capsule instead).
    pub fn size(&self) -> String {
        let n = |k: usize, what: &str| format!("{k} {what}{}", if k == 1 { "" } else { "s" });
        if self.is_pipeline() {
            return n(self.direct().filter(|m| !m.agent.team.sub).count(), "stage");
        }
        let (mut helpers, mut pipes, mut subs) = (0, 0, 0);
        for m in self.direct() {
            match () {
                _ if m.agent.team.sub => subs += 1,
                _ if m.agent.kind == AgentKind::Pipeline => pipes += 1,
                _ => helpers += 1,
            }
        }
        let parts: Vec<String> =
            [(helpers, "helper"), (pipes, "pipeline"), (subs, "sub-agent")].into_iter().filter(|(k, _)| *k > 0).map(|(k, w)| n(k, w)).collect();
        if parts.is_empty() { n(0, "helper") } else { parts.join(" · ") }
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

/// One thing in a closed team's capsule row.
#[derive(Clone, Debug)]
pub enum Step {
    /// A nested pipeline's name, before its stages.
    Heading(Arc<str>),
    /// A pipeline's stage: drawn as steps, joined to the one before unless it's the same
    /// stage ([`same_step`]).
    Stage(Arc<Agent>),
    Helper(Arc<Agent>),
}

impl Step {
    pub fn agent(&self) -> Option<&Agent> {
        match self {
            Step::Heading(_) => None,
            Step::Stage(a) | Step::Helper(a) => Some(a),
        }
    }
}

/// Whether two helpers side by side in a row are one step (the same stage, like `build`
/// and `build-2`) rather than one after the other.
pub fn same_step(a: &Agent, b: &Agent) -> bool {
    step_of(a) == step_of(b)
}

/// The step of a pipeline a stage's agent belongs to: its role, else its name.
fn step_of(a: &Agent) -> &str {
    a.team.role.as_deref().filter(|r| !r.is_empty()).unwrap_or(&a.name)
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

/// `agents` (as the tracker sorted them) as cards: each agent under the one that started
/// it, when that one is listed too, and teams sorted by their most urgent member.
pub fn groups(agents: &[Arc<Agent>]) -> Vec<Arc<Group>> {
    let keys: HashSet<AgentKey> = agents.iter().map(|a| a.pane).collect();
    let parent = |a: &Agent| a.team.parent.filter(|p| *p != a.pane && keys.contains(p));
    let mut children: HashMap<AgentKey, Vec<&Arc<Agent>>> = HashMap::new();
    for a in agents {
        if let Some(p) = parent(a) {
            children.entry(p).or_default().push(a);
        }
    }
    for kids in children.values_mut() {
        kids.sort_by_key(|a| (a.status, a.team.started, a.pane));
    }

    let mut placed: HashSet<AgentKey> = HashSet::new();
    let mut out = Vec::new();
    let team = |lead: &Arc<Agent>, placed: &mut HashSet<AgentKey>| {
        placed.insert(lead.pane);
        let mut members = Vec::new();
        // Depth first, so a helper's own helpers come right after it.
        let mut stack: Vec<(&Arc<Agent>, usize)> = children.get(&lead.pane).map(|k| k.iter().rev().map(|a| (*a, 1)).collect()).unwrap_or_default();
        while let Some((a, depth)) = stack.pop() {
            if !placed.insert(a.pane) {
                continue;
            }
            members.push(Member { agent: Arc::clone(a), depth });
            if let Some(k) = children.get(&a.pane) {
                stack.extend(k.iter().rev().map(|c| (*c, depth + 1)));
            }
        }
        // A pipeline's own state is its runner's printing; its stages' is what matters (a
        // pipeline nested in a team too).
        // A sub-agent only keeps its team working (its finishing isn't the team's: its
        // agent says when that is done).
        let counts = |a: &Agent| (a.kind != AgentKind::Pipeline || !children.contains_key(&a.pane)) && (!a.team.sub || a.status == Status::Working);
        let status = members
            .iter()
            .map(|m| &*m.agent)
            .filter(|a| counts(a))
            .map(|a| a.status)
            .chain(counts(lead).then_some(lead.status))
            .min()
            .unwrap_or(lead.status);
        let lead = if status == lead.status { Arc::clone(lead) } else { Arc::new(Agent { status, ..Agent::clone(lead) }) };
        Arc::new(Group { lead, members })
    };
    for a in agents.iter().filter(|a| parent(a).is_none()) {
        let g = team(a, &mut placed);
        out.push(g);
    }
    // Anything left was in a loop of parents (which nex-host never makes): on its own.
    for a in agents {
        if !placed.contains(&a.pane) {
            let g = team(a, &mut placed);
            out.push(g);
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

    #[test]
    fn a_pipelines_steps_keep_their_order_whatever_their_agents_are_doing() {
        let mut pipe = agent(1, Status::Working, None, 0);
        pipe.kind = AgentKind::Pipeline;
        let stage = |pane, role: &str, status, started| {
            let mut a = agent(pane, status, Some(1), started);
            a.team.role = Some(role.into());
            a
        };
        let mut agents = vec![
            pipe,
            stage(2, "build", Status::Working, 10),
            stage(3, "build", Status::Done, 20),
            stage(4, "merge", Status::NeedsYou, 30),
            // A builder started after the merge stage is still a builder.
            stage(5, "build", Status::Idle, 40),
        ];
        let panes = |g: &Group| g.strip().iter().filter_map(|s| s.agent()).map(|a| num(a.pane)).collect::<Vec<_>>();
        let g = &groups(&agents)[0];
        assert_eq!(g.members.iter().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), [4, 3, 2, 5], "the list is by status");
        assert_eq!(panes(g), [3, 2, 5, 4], "the steps are build then merge, the builders by status");
        assert!(g.strip().iter().all(|s| matches!(s, Step::Stage(_))));

        // The same pipeline, asked for by an agent with a helper of its own that needs it.
        agents[0].team.parent = Some(key(9));
        agents.push(agent(9, Status::Idle, None, 0));
        agents.push(agent(8, Status::NeedsYou, Some(9), 50));
        let g = &groups(&agents)[0];
        let steps: Vec<String> = g.strip().iter().map(|s| s.agent().map_or("heading".into(), |a| num(a.pane).to_string())).collect();
        assert_eq!(steps, ["8", "heading", "3", "2", "5", "4"], "helpers by status, the stages in order");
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

    #[test]
    fn a_pipeline_an_agent_asked_for_is_in_its_card_as_steps() {
        let mut pipe = agent(2, Status::Working, Some(1), 10);
        pipe.kind = AgentKind::Pipeline;
        pipe.name = "feature".into();
        let stage = |pane, name: &str, role: &str, started| {
            let mut a = agent(pane, Status::Working, Some(2), started);
            a.name = name.into();
            a.team.role = Some(role.into());
            a
        };
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            pipe,
            stage(3, "build", "build", 20),
            stage(4, "build-2", "build", 30),
            Agent { status: Status::Idle, ..stage(5, "merge", "merge", 40) },
            agent(6, Status::Idle, Some(1), 50),
        ];
        let g = groups(&agents);
        assert_eq!(g.len(), 1, "one card: the agent, its pipeline and its stages");
        assert_eq!(g[0].lead.status, Status::Working, "the stages' status counts");
        let all_idle: Vec<Agent> =
            agents.iter().map(|a| if a.kind == AgentKind::Pipeline { a.clone() } else { Agent { status: Status::Idle, ..a.clone() } }).collect();
        assert_eq!(groups(&all_idle)[0].lead.status, Status::Idle, "not the runner printing");
        assert_eq!(g[0].size(), "1 helper · 1 pipeline");

        let strip: Vec<String> = g[0]
            .strip()
            .iter()
            .map(|s| match s {
                Step::Heading(n) => format!("{n}:"),
                Step::Stage(a) => format!("stage {}", a.name),
                Step::Helper(a) => format!("helper {}", a.name),
            })
            .collect();
        assert_eq!(strip, ["feature:", "stage build", "stage build-2", "stage merge", "helper a6"]);
        assert!(same_step(&agents[2], &agents[3]) && !same_step(&agents[3], &agents[4]), "build and build-2 are one step");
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
        assert_eq!(g[0].size(), "2 sub-agents");
        assert!(g[0].strip().iter().all(|s| matches!(s, Step::Helper(_))));

        // One that finished doesn't make its agent's card done.
        let g = groups(&[agent(1, Status::Working, None, 0), sub(3, Status::Done, 1, 20)]);
        assert_eq!(g[0].lead.status, Status::Working);
        let g = groups(&[agent(1, Status::Idle, None, 0), sub(3, Status::Done, 1, 20), agent(4, Status::Idle, Some(1), 5)]);
        assert_eq!((g[0].lead.status, g[0].size()), (Status::Idle, "1 helper · 1 sub-agent".to_string()));
    }

    #[test]
    fn a_stages_sub_agents_sit_under_it_not_among_the_steps() {
        let mut pipe = agent(1, Status::Working, None, 0);
        pipe.kind = AgentKind::Pipeline;
        let stage = |pane, started| {
            let mut a = agent(pane, Status::Idle, Some(1), started);
            a.team.role = Some(format!("s{pane}"));
            a
        };
        let agents = vec![pipe.clone(), stage(2, 10), stage(3, 20), sub(4, Status::Working, 2, 15), sub(5, Status::Working, 2, 16)];
        let g = groups(&agents);
        assert_eq!(shape(&g), vec![(1, Status::Working, vec![(2, 1), (4, 2), (5, 2), (3, 1)])]);
        assert_eq!(g[0].size(), "2 stages");
        let steps: Vec<u64> = g[0].strip().iter().filter_map(|s| s.agent()).map(|a| num(a.pane)).collect();
        assert_eq!(steps, [2, 3]);
        assert_eq!((g[0].subs_of(key(2)), g[0].subs_of(key(3))), (2, 0));

        // The same pipeline started by an agent: its stages are steps, their sub-agents aren't.
        let mut nested = agents.clone();
        nested[0].team.parent = Some(key(9));
        nested.push(agent(9, Status::Idle, None, 0));
        let g = groups(&nested);
        let steps: Vec<String> = g[0].strip().iter().map(|s| s.agent().map_or("heading".into(), |a| num(a.pane).to_string())).collect();
        assert_eq!(steps, ["heading", "2", "3"]);
        assert_eq!(g[0].subs_of(key(2)), 2);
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

    fn pipe(pane: u64, parent: Option<u64>, started: u64) -> Agent {
        Agent { kind: AgentKind::Pipeline, ..agent(pane, Status::Working, parent, started) }
    }

    fn stage(pane: u64, parent: u64, started: u64) -> Agent {
        let mut a = agent(pane, Status::Idle, Some(parent), started);
        a.team.role = Some(format!("s{pane}"));
        a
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
        // (The pipeline is at work, so it comes before the idle helper.) The lead's pipeline
        // is flush with no connector, its stages one step in; the pipeline its stage ran hangs
        // off that stage, and so does the helper its stage spawned; plain helpers outside a
        // pipeline have none; sub-agents hang off their agent.
        let rows =
            [(3, "·"), (4, "  ├"), (5, "    ├"), (6, "      ├"), (7, "        └"), (8, "      └"), (9, "    └"), (10, "  └"), (2, "·"), (11, "  └")];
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
    fn plain_helpers_have_no_connector_and_go_a_step_in_under_a_helper() {
        let agents = vec![
            agent(1, Status::Idle, None, 0),
            agent(2, Status::Idle, Some(1), 10),
            agent(3, Status::Idle, Some(2), 20),
            agent(4, Status::Idle, Some(3), 30),
            agent(5, Status::Idle, Some(3), 40),
            sub(6, Status::Idle, 2, 50),
        ];
        let g = groups(&agents);
        assert_eq!(tree(&g[0]), want(&[(2, "·"), (3, "  ·"), (4, "    ·"), (5, "    ·"), (6, "  └")]));
        // A pipeline a helper ran sits at the helper's level.
        let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), pipe(3, Some(2), 20), stage(4, 3, 30)]);
        assert_eq!(tree(&g[0]), want(&[(2, "·"), (3, "·"), (4, "  └")]));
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
}
