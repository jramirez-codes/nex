//! Teams and the board. The helpers several files share are here:
//!
//! - `board`: order, sections, teams and status.
//! - `tree`: branches, their levels and connectors.
//! - `order`: the order of the cards inside a section.
//! - `steps`: a pipeline's steps.

use std::time::Instant;

use super::*;
use crate::agents::model::{Source, Status, Team};

mod board;
mod order;
mod steps;
mod tree;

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

fn board(agents: &[Agent]) -> Board {
    let shared: Vec<Arc<Agent>> = agents.iter().cloned().map(Arc::new).collect();
    super::board(&shared, Agent::label)
}

fn pipe(pane: u64, parent: Option<u64>, started: u64) -> Agent {
    Agent { kind: AgentKind::Pipeline, ..agent(pane, Status::Working, parent, started) }
}

fn stage(pane: u64, parent: u64, started: u64) -> Agent {
    let mut a = agent(pane, Status::Idle, Some(parent), started);
    a.team.role = Some(format!("s{pane}"));
    a
}

fn sub(pane: u64, status: Status, parent: u64, started: u64) -> Agent {
    let mut a = agent(pane, status, Some(parent), started);
    a.team.sub = true;
    a.team.role = Some("Explore".into());
    a
}
