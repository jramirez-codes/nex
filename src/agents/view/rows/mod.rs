//! What each row of the list shows, worked out once per change of the list of agents
//! ([`Agents::generation`](crate::agents::model::Agents::generation)) rather than every
//! frame: the [`Board`](crate::agents::group::Board) flattened into rows (each team's top
//! row, then its members depth first), with each row's words, badge, place in its team's
//! tree, a pipeline's steps and an agent's links to the pipelines it started, and the
//! header's counts; a standalone agent's card, local or on an ssh host, also holds its folder's
//! project notes (a Notes row, its folders and notes, and `+ New note`, after the card's members),
//! even when the folder has none yet. A frame only reads it: what changes on its own (the time in a
//! state, what's on screen, the pointer) is worked out as it's drawn.
//!
//! The types are here ([`Rows`] and what's in it): start with them.
//!
//! - `blob`: which rows' badges are the liquid blob, and how many agents are at work under each.
//! - `build`: the rows from the list of agents and the notes.
//! - `describe`: what a row says: names, badges, steps, meta, the header's counts.
//! - `notes`: a card's Notes group, its folders nested as on disk.

mod blob;
mod build;
mod describe;
mod notes;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[cfg(test)]
pub(in crate::agents::view) use describe::host_tilde;
pub(in crate::agents::view) use notes::note_key;

use crate::agents::model::{Agent, AgentKey, Source, Status};
use crate::project_notes::Folder;
use crate::project_notes::store::{Host, Identity};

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
    /// A hollow ring: not started yet. Nothing is ever this yet: `nex-host` doesn't list
    /// the stages of a pipeline that haven't started.
    Queued,
    /// Grey.
    Idle,
    /// A red cross: a pipeline's run that finished with work not approved.
    Failed,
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
    /// The "Notes" row of an agent's card: its folder's notes, folding on a click.
    NotesGroup,
    /// A folder of notes, under the Notes row or a folder it is in.
    NoteFolder,
    /// One project note, under the Notes row or a folder.
    Note,
    /// `+ New note`, the last row of a Notes group.
    NewNote,
}

impl RowKind {
    /// Whether it is one of the Notes group's rows.
    pub(super) fn is_note(self) -> bool {
        matches!(self, RowKind::NotesGroup | RowKind::NoteFolder | RowKind::Note | RowKind::NewNote)
    }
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
    /// A branch glyph and `<short>` in the monospace font, the full path shown on hover.
    Worktree { short: String, path: String },
    /// `Tab N` (the tab's index here, drawn one-based), in the accent color while the agent
    /// is on screen.
    Tab(usize),
}

/// What a Notes group's row stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agents) struct NoteRow {
    /// Its key ([`AgentKey::Note`]): a notes row is never an agent.
    pub(in crate::agents) key: AgentKey,
    /// The folder whose notes they are.
    pub(in crate::agents) folder: Folder,
    pub(in crate::agents) item: NoteItem,
}

/// Which of the group's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agents) enum NoteItem {
    /// The Notes row, over `count` notes.
    Group { count: usize },
    /// A folder of notes: its path in the notes folder (`plans/q1`), and how many notes are in
    /// it at any depth.
    Folder { path: String, count: usize },
    /// A note: its file, when it was last edited (unix ms) for its age, and which note it is
    /// (for a delete, which must not hit another that has taken the file's name since).
    Note { file: String, edited_at: u64, identity: Identity },
    /// `+ New note`.
    New,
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
    /// While a pipeline run it started is working: how many agents are at work under it (in
    /// those runs, and its own sub-agents). Its badge is then the liquid blob. `None` on a
    /// pipeline, on anything inside one, and on an agent with no run at work.
    pub(super) blob: Option<usize>,
    /// Line 1, bold: an agent's name, a stage's or helper's session name, a sub-agent's type.
    pub(super) name: String,
    /// Line 2 (a desktop sub row's: after its name on line 1): what it's on; a pipeline's,
    /// the last thing that happened. Orange when the badge is [`Badge::NeedsYou`].
    pub(super) task: Option<String>,
    /// A pipeline's: on line 1 after its name (`<folder> · from <agent> · Tab N`); anyone
    /// else's: line 3 (`<kind> · <folder or worktree> · Tab N`).
    pub(super) meta: Vec<Meta>,
    /// A pipeline's step bar; empty for anything else.
    pub(super) steps: Vec<StepGroup>,
    /// A Notes group's row: what it stands for. `None` on every other row.
    pub(super) note: Option<NoteRow>,
}

impl Row {
    /// The folder whose notes this card can hold: a standalone agent's top row, its agent
    /// working in a folder, on this machine or on an ssh host (the host's own `direct` route is
    /// the app's to fill in). Pipelines, members and notes rows have none.
    pub(super) fn notes_folder(&self) -> Option<Folder> {
        if self.kind != RowKind::Agent || self.parent.is_some() {
            return None;
        }
        match (&self.agent.source, self.agent.cwd.as_deref()) {
            (Source::Local | Source::Daemon { .. }, Some(dir)) => Some(Folder::local(dir.to_path_buf())),
            (Source::Remote { target, .. }, Some(dir)) => Some(Folder::remote(Host::ssh(target.clone()), dir.to_path_buf())),
            _ => None,
        }
    }

    /// Its key: a notes row's own, else its agent's.
    pub(super) fn key(&self) -> AgentKey {
        self.note.as_ref().map_or(self.agent.pane, |n| n.key)
    }
}

/// A team's rows: its top row, then its members, then its notes rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TeamSpan {
    /// Its top row's agent.
    pub(super) key: AgentKey,
    /// Its rows in [`Rows::rows`]; the first is its top row.
    pub(super) rows: Range<usize>,
    /// Where its notes rows start in [`Rows::rows`] (`rows.end` when it has none).
    pub(super) notes: usize,
}

impl TeamSpan {
    /// Whether it has members to open (its notes rows aren't members).
    pub(super) fn is_team(&self) -> bool {
        self.notes - self.rows.start > 1
    }

    /// Whether its card opens: it has members or a Notes group (its expandable content), so
    /// its top row has the chevron. A closed card shows only its top row.
    pub(super) fn opens(&self) -> bool {
        self.rows.end - self.rows.start > 1
    }

    /// Its members' rows, not its top row or its notes rows.
    pub(super) fn members(&self) -> Range<usize> {
        self.rows.start + 1..self.notes
    }
}

/// Every row of the list, worked out once per change of the list (see the module docs).
pub(super) struct Rows {
    /// The generation of the list it was made from, and of the notes.
    pub(super) generation: u64,
    pub(super) notes_generation: u64,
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
    /// Whether anything in the list moves while nothing changes (a working badge breathes, a blob
    /// morphs).
    pub(super) breathes: bool,
    /// Each row's index, by its agent's key.
    pub(super) index: HashMap<AgentKey, usize>,
}

impl Rows {
    /// The folder a right-click on row `i` offers to make a note in: an agent card's top row
    /// whose card has its Notes group. Not for a card on a host that can't keep notes (an
    /// older nex-host) or hasn't been listed yet: the library gave it no group.
    pub(super) fn new_note_folder(&self, i: usize) -> Option<Folder> {
        let row = self.rows.get(i)?;
        let group = self.rows.get(self.teams.get(row.team)?.notes)?;
        if group.kind != RowKind::NotesGroup {
            return None;
        }
        row.notes_folder()
    }

    /// The row with key `key`.
    pub(super) fn find(&self, key: AgentKey) -> Option<usize> {
        self.index.get(&key).copied()
    }

    /// The team row `row` is in.
    #[cfg(test)]
    pub(super) fn team_of(&self, row: usize) -> &TeamSpan {
        &self.teams[self.rows[row].team]
    }
}
