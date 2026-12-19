//! What each row of the list shows, worked out once per change of the list of agents
//! ([`Agents::generation`](crate::agents::model::Agents::generation)) rather than every
//! frame: the [`Board`](crate::agents::group::Board) flattened into rows (each team's top
//! row, then its members depth first), with each row's words, badge, place in its team's
//! tree, a pipeline's steps and an agent's links to the pipelines it started, and the
//! header's counts. A frame only reads it: what changes on its own (the time in a state,
//! what's on screen, the pointer) is worked out as it's drawn.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::agents::model::{Agent, AgentKey, Agents, Status};

/// How a row's status shows: the badge on its avatar, its segment in a pipeline's step bar,
/// the dot on a link to it, and the header's counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Badge {
    /// Green, breathing.
    Working,
    /// Orange; the row's task is orange too.
    NeedsYou,
    /// Purple: a pipeline's stage that finished its turn while its run has work in review.
    InReview,
    /// A blue check.
    Done,
    /// A hollow ring: not started yet.
    Queued,
    /// Grey.
    Idle,
}

impl Badge {
    /// What it says where a word is wanted (a hover, a row with no age yet).
    pub fn label(self) -> &'static str {
        match self {
            Badge::Working => "Working",
            Badge::NeedsYou => "Needs you",
            Badge::InReview => "In review",
            Badge::Done => "Done",
            Badge::Queued => "Queued",
            Badge::Idle => "Idle",
        }
    }
}

/// A section of the list: Pipelines first, then the standalone agents by status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Section {
    Pipelines,
    Status(Status),
}

impl Section {
    /// Its header: "Pipelines", "Needs you", "Working", "Idle", "Done".
    pub(super) fn title(self) -> &'static str {
        match self {
            Section::Pipelines => "Pipelines",
            Section::Status(s) => s.label(),
        }
    }
}

/// Which shape a row has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    /// A pipeline run's top row: name and where it came from, its task, its step bar.
    Pipeline,
    /// A standalone agent's top row: name, task, meta line, its pipeline links.
    Agent,
    /// A member of a team (a stage, a helper, a sub-agent): compact.
    Sub,
}

/// One piece of a row's meta line (line 3, or line 1 after a pipeline's name), joined with
/// ` · ` when drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Meta {
    /// Plain, quiet: the agent's kind (`claude`), its folder (`nex`).
    Text(String),
    /// `from <name>`, the name a little brighter: the agent that started a pipeline.
    From(String),
    /// `from a shell`: a pipeline nothing listed started.
    Shell,
    /// `⎇ <short>` in the monospace font, the full path shown on hover.
    Worktree { short: String, path: String },
    /// `Tab N` (the tab's index here, drawn one-based), in the accent color while the agent
    /// is on screen.
    Tab(usize),
}

/// A step of a pipeline's bar: its stages' segments, grouped under its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StepGroup {
    /// `Plan`, `Build` (the stage's role, capitalized).
    pub(super) name: String,
    /// One per stage, in order.
    pub(super) stages: Vec<Badge>,
    /// Its stages that are in (finished, or in review): "N of M in".
    pub(super) finished: usize,
    /// Every stage finished: drawn with a check.
    pub(super) done: bool,
    /// The step the run is on (the first not done): drawn bold, with "N of M in" when it has
    /// more than one stage.
    pub(super) current: bool,
}

/// A link under an agent's row to a pipeline it started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RunLink {
    pub(super) pipeline: AgentKey,
    pub(super) name: String,
    /// The pipeline's own badge (its row's), for the link's dot.
    pub(super) badge: Badge,
}

/// One row of the list.
#[derive(Clone, Debug)]
pub(super) struct Row {
    /// The agent (a team's top row: its lead, with the team's status). Shared with the
    /// tracker, not copied.
    pub(super) agent: Arc<Agent>,
    pub(super) kind: RowKind,
    /// The team it's in, by index in [`Rows::teams`].
    pub(super) team: usize,
    /// The row it hangs off (by index in [`Rows::rows`]): `None` for a team's top row.
    pub(super) parent: Option<usize>,
    /// How many steps in it sits ([`Branch::level`](crate::agents::group::Branch::level));
    /// 0 for a top row.
    pub(super) level: usize,
    /// It hangs off its parent by a connector ([`Branch::linked`](crate::agents::group::Branch::linked)).
    pub(super) linked: bool,
    /// Its connector ends here (`└`) ([`Branch::last`](crate::agents::group::Branch::last)).
    pub(super) last: bool,
    pub(super) badge: Badge,
    /// Line 1, bold: an agent's name, a stage's or helper's session name, a sub-agent's type.
    pub(super) name: String,
    /// Line 2 (a desktop sub row's: after its name on line 1): what it's on; a pipeline's,
    /// the last thing that happened. Orange when the badge is [`Badge::NeedsYou`].
    pub(super) task: Option<String>,
    /// A pipeline's: on line 1 after its name (`<folder> · from <agent> · Tab N`); anyone
    /// else's: line 3 (`<kind> · <folder or ⎇ worktree> · Tab N`).
    pub(super) meta: Vec<Meta>,
    /// A pipeline's step bar; empty for anything else.
    pub(super) steps: Vec<StepGroup>,
    /// The pipelines this agent started, as links under its row.
    pub(super) links: Vec<RunLink>,
}

impl Row {
    pub(super) fn key(&self) -> AgentKey {
        self.agent.pane
    }
}

/// A team's rows: its top row, then its members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TeamSpan {
    /// Its top row's agent.
    pub(super) key: AgentKey,
    /// Its rows in [`Rows::rows`]; the first is its top row.
    pub(super) rows: Range<usize>,
}

impl TeamSpan {
    /// Whether it has members to open.
    pub(super) fn is_team(&self) -> bool {
        self.rows.len() > 1
    }
}

/// Every row of the list, worked out once per change of the list (see the module docs).
pub(super) struct Rows {
    /// The generation of the list it was made from.
    pub(super) generation: u64,
    /// Every row: section by section, team by team, a team's top row then its members in
    /// [`Group::members`](crate::agents::group::Group::members)' order.
    pub(super) rows: Vec<Row>,
    pub(super) teams: Vec<TeamSpan>,
    /// Each section with its teams (a range of [`Rows::teams`]); empty sections are left
    /// out.
    pub(super) sections: Vec<(Section, Range<usize>)>,
    /// The header's counts, non-zero ones only, in this order: `(NeedsYou, "2 need you")`,
    /// `(Working, "7 working")`, `(InReview, "1 in review")`. Agents only, not pipelines.
    pub(super) counts: Vec<(Badge, String)>,
    /// Whether anything in the list moves while nothing changes (a working badge breathes).
    pub(super) breathes: bool,
    /// Each row's index, by its agent's key.
    pub(super) index: HashMap<AgentKey, usize>,
}

impl Rows {
    /// `agents` as rows (see the module docs).
    pub(super) fn new(agents: &Agents) -> Rows {
        Rows {
            generation: agents.generation(),
            rows: Vec::new(),
            teams: Vec::new(),
            sections: Vec::new(),
            counts: Vec::new(),
            breathes: false,
            index: HashMap::new(),
        }
    }

    /// The row of the agent with key `key`.
    pub(super) fn find(&self, key: AgentKey) -> Option<usize> {
        self.index.get(&key).copied()
    }

    /// The team row `row` is in.
    pub(super) fn team_of(&self, row: usize) -> &TeamSpan {
        &self.teams[self.rows[row].team]
    }
}
