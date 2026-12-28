//! Teams, and the board the Agents pane lists them on. A Claude Code / Codex agent that
//! started others (`nex-host spawn`, or sub-agents of its own) is a team of its helpers,
//! each helper's own helpers under it; a pipeline is a team of its stages. Everything else
//! (an agent nobody started, whose helpers are gone) is a team of one.
//!
//! [`board()`] sorts the teams for the pane: Pipelines first, newest run first, never moving
//! between sections: each run started from a shell as the lead of its own team, and each
//! agent that started runs as the lead of a team holding them (agent, run, its stages, what
//! they started), listed there only, not again by its status. The other teams are in
//! sections by status after it (`SECTIONS` in `board`), Idle last, each sorted by the agent's
//! type, then by the name its card shows, whatever its tab. A team's status is its most urgent member's,
//! so a helper that needs you brings its whole team up to Needs You. Inside a team, helpers
//! are ordered like the sections are (the ones that need you, then done, working and idle,
//! each in the order they started, a helper's own helpers under it, sorted among
//! themselves). A pipeline's stages keep the pipeline's order in its step bar
//! ([`Group::steps`]): only the agents of one step change places.
//!
//! Teams share the tracker's agents (`Arc`) rather than copying them, and are themselves
//! shared (`Arc<Group>`): the view makes them once per change of the list, not per frame.
//!
//! This file holds a team ([`Group`]) and its open card's tree; start here, then:
//!
//! - `board`: the teams as the pane lists them ([`board()`]), and, for the tests only, all of
//!   them in one list (`groups`).
//! - `order`: the order of the cards inside a section.
//! - `steps`: a pipeline's steps.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::model::{Agent, AgentKey, AgentKind, Status};

mod board;
mod order;
mod steps;

#[cfg(test)]
pub use board::groups;
pub use board::{Board, Origin, board};
use order::card_key;
use steps::by_step;
pub use steps::{numbered, step_of};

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

#[cfg(test)]
mod tests;
