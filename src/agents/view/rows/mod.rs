//! What each row of the list shows, worked out once per change of the list of agents
//! ([`Agents::generation`](crate::agents::model::Agents::generation)) rather than every
//! frame: the [`Board`](crate::agents::group::Board) flattened into rows (each team's top
//! row, then its members depth first), with each row's words, badge, place in its team's
//! tree, a pipeline's steps and an agent's links to the pipelines it started, and the
//! header's counts; a standalone agent's card, local or on an ssh host, also holds its folder's
//! project notes (a Notes row, a row per note and `+ New note`, after the card's members), even
//! when the folder has none yet. A frame only reads it: what changes on its own (the time in a
//! state, what's on screen, the pointer) is worked out as it's drawn.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use crate::agents::group::{Board, Group, Origin, board, step_of};
use crate::agents::model::{Agent, AgentKey, AgentKind, Agents, Source, Status};
use crate::agents::view::paint::text;
use crate::project_notes::store::{Host, Identity};
use crate::project_notes::{Folder, Library};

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
    /// One project note, under the Notes row.
    Note,
    /// `+ New note`, the last row of a Notes group.
    NewNote,
}

impl RowKind {
    /// Whether it is one of the Notes group's rows.
    pub(super) fn is_note(self) -> bool {
        matches!(self, RowKind::NotesGroup | RowKind::Note | RowKind::NewNote)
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
            (Source::Local, Some(dir)) => Some(Folder::local(dir.to_path_buf())),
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
    /// Whether anything in the list moves while nothing changes (a working badge breathes).
    pub(super) breathes: bool,
    /// Each row's index, by its agent's key.
    pub(super) index: HashMap<AgentKey, usize>,
}

impl Rows {
    /// `agents` as rows, with each standalone agent's folder's notes from `notes` (see the
    /// module docs).
    pub(super) fn new(agents: &Agents, notes: &Library) -> Rows {
        let board = board(agents);

        let mut rows = Rows {
            generation: agents.generation(),
            notes_generation: notes.generation(),
            rows: Vec::new(),
            teams: Vec::new(),
            sections: Vec::new(),
            counts: Vec::new(),
            breathes: false,
            index: HashMap::new(),
        };
        let section = |rows: &mut Rows, which: Section, teams: &[Arc<Group>]| {
            let first = rows.teams.len();
            for g in teams {
                rows.add_team(&board, g, notes);
            }
            rows.sections.push((which, first..rows.teams.len()));
        };
        if !board.pipelines.is_empty() {
            section(&mut rows, Section::Pipelines, &board.pipelines);
        }
        for (status, teams) in &board.sections {
            section(&mut rows, Section::Status(*status), teams);
        }

        rows.index = rows.rows.iter().enumerate().map(|(i, r)| (r.key(), i)).collect();
        rows.breathes = rows.rows.iter().any(|r| r.badge == Badge::Working && r.note.is_none());
        // In review: as many as the runs themselves say, not the stages marked for them.
        let review = board.pipelines.iter().map(|g| text::in_review(&g.lead)).sum();
        rows.counts = header_counts(agents, review);
        rows
    }

    /// `g`'s rows: its top row, then its members, then its notes group.
    fn add_team(&mut self, board: &Board, g: &Group, notes: &Library) {
        let team = self.teams.len();
        let top = self.rows.len();
        // A pipeline's stages are its direct members that aren't sub-agents.
        let reviewing = if g.is_pipeline() { in_review(g) } else { HashSet::new() };
        let in_stage = |a: &Agent| stage_badge(a, &reviewing);
        let steps = if g.is_pipeline() { step_bar(g, &in_stage) } else { Vec::new() };
        let lead = &g.lead;
        let (name, task) = top_lines(lead);
        self.rows.push(Row {
            agent: Arc::clone(lead),
            kind: if g.is_pipeline() { RowKind::Pipeline } else { RowKind::Agent },
            team,
            parent: None,
            level: 0,
            linked: false,
            last: false,
            badge: if g.is_pipeline() { pipeline_badge(g) } else { badge_of(lead.status) },
            name,
            task,
            meta: if g.is_pipeline() { pipeline_meta(lead, board.origins.get(&lead.pane)) } else { agent_meta(lead, true) },
            steps,
            note: None,
        });
        for (m, b) in g.members.iter().zip(g.branches()) {
            let a = &m.agent;
            let stage = g.is_pipeline() && m.depth == 1 && !a.team.sub;
            let badge = match board.runs.get(&a.pane) {
                // A run nested under the agent that started it: how the run stands.
                Some(run) => run_badge(a, *run),
                None if stage => in_stage(a),
                None => badge_of(a.status),
            };
            let name = if a.team.sub {
                a.team.role.as_deref().map(str::trim).filter(|r| !r.is_empty()).unwrap_or("sub-agent").to_string()
            } else {
                text::session_name(a)
            };
            let (name, task) = distinct(name, text::task(a));
            self.rows.push(Row {
                agent: Arc::clone(a),
                kind: RowKind::Sub,
                team,
                parent: Some(b.parent.map_or(top, |j| top + 1 + j)),
                level: b.level,
                linked: b.linked,
                last: b.last,
                badge,
                name,
                task,
                meta: agent_meta(a, false),
                steps: Vec::new(),
                note: None,
            });
        }
        let members_end = self.rows.len();
        if !g.is_pipeline() {
            self.add_notes(team, top, notes);
        }
        self.teams.push(TeamSpan { key: g.lead.pane, rows: top..self.rows.len(), notes: members_end });
    }

    /// The Notes group of the card whose top row is `top`, when its agent is standalone, works
    /// in a folder and `notes` lists that folder (it doesn't for a remote folder whose host
    /// hasn't been listed, or whose nex-host is too old): the Notes row, a row per note,
    /// `+ New note`. A folder without notes still gets the group.
    fn add_notes(&mut self, team: usize, top: usize, notes: &Library) {
        let lead = Arc::clone(&self.rows[top].agent);
        let Some(folder) = self.rows[top].notes_folder() else { return };
        let dir = &folder.dir;
        let Some(list) = notes.notes(&folder) else { return };
        let key = |which: &str| {
            let mut h = DefaultHasher::new();
            (lead.pane, &folder, which).hash(&mut h);
            AgentKey::Note(h.finish())
        };
        let row = |parent: usize, level: usize, last: bool, name: String, meta: Vec<Meta>, item: NoteItem, key: AgentKey| Row {
            agent: Arc::clone(&lead),
            kind: match item {
                NoteItem::Group { .. } => RowKind::NotesGroup,
                NoteItem::Note { .. } => RowKind::Note,
                NoteItem::New => RowKind::NewNote,
            },
            team,
            parent: Some(parent),
            level,
            linked: level > 0,
            last,
            badge: Badge::Idle,
            name,
            task: None,
            meta,
            steps: Vec::new(),
            note: Some(NoteRow { key, folder: folder.clone(), item }),
        };
        let count = list.len();
        let words = match count {
            0 => "No notes".to_string(),
            1 => "1 note".to_string(),
            _ => format!("{count} notes"),
        };
        let shown = match folder.host() {
            None => crate::uri::tilde(dir),
            Some(_) => host_tilde(dir),
        };
        let group = self.rows.len();
        let meta = vec![Meta::Text(words), Meta::Text(shown)];
        self.rows.push(row(top, 0, false, "Notes".into(), meta, NoteItem::Group { count }, key("group")));
        for n in list {
            let who = n.started_by.as_ref().map_or("Someone", |a| a.label()).to_string();
            let mut meta = vec![Meta::Text(who)];
            if n.boxes > 0 {
                meta.push(Meta::Text(format!("{}/{} done", n.checked, n.boxes)));
            }
            let item = NoteItem::Note { file: n.file.clone(), edited_at: n.edited_at, identity: Identity::of(n) };
            self.rows.push(row(group, 1, false, n.title.clone(), meta, item, key(&n.file)));
        }
        self.rows.push(row(group, 1, true, "New note".into(), Vec::new(), NoteItem::New, key("+new")));
    }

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

    /// The row of the agent with key `key`.
    #[cfg(test)]
    pub(super) fn find(&self, key: AgentKey) -> Option<usize> {
        self.index.get(&key).copied()
    }

    /// The team row `row` is in.
    #[cfg(test)]
    pub(super) fn team_of(&self, row: usize) -> &TeamSpan {
        &self.teams[self.rows[row].team]
    }
}

/// A folder on an ssh host as `~/…` when it is under a home folder there (`/home/<user>/`,
/// `/Users/<user>/`, `/root/`): this machine's home says nothing about the host's. Else the
/// path as it is.
pub(super) fn host_tilde(dir: &std::path::Path) -> String {
    let path = dir.to_string_lossy();
    let rest = path
        .strip_prefix("/root")
        .or_else(|| ["/home/", "/Users/"].iter().find_map(|h| path.strip_prefix(h)).and_then(|p| p.find('/').map(|i| &p[i..]).or(Some(""))));
    match rest {
        Some("") => "~".to_string(),
        Some(r) if r.starts_with('/') => format!("~{r}"),
        _ => path.into_owned(),
    }
}

/// A pipeline's own badge: how its run stands now. One of its stages needing you, else one at
/// work, wins over the team's status, whose unseen Done (a stage that finished) would
/// otherwise show a check while the others still work.
fn pipeline_badge(g: &Group) -> Badge {
    run_badge(&g.lead, g.run_status())
}

/// A run's badge, `status` being how it stands: once it has finished, a check if all its
/// work was approved, a red cross if not.
fn run_badge(pipeline: &Agent, status: Status) -> Badge {
    let ended = pipeline.task.as_deref().and_then(|t| text::finish(nex_host::proto::split_pipeline_title(t).1));
    match (status, ended) {
        (Status::Idle | Status::Done, Some(end)) => {
            if end.ok {
                Badge::Done
            } else {
                Badge::Failed
            }
        }
        _ => badge_of(status),
    }
}

/// How `status` shows.
fn badge_of(status: Status) -> Badge {
    match status {
        Status::Working => Badge::Working,
        Status::NeedsYou => Badge::NeedsYou,
        Status::Done => Badge::Done,
        Status::Idle => Badge::Idle,
    }
}

/// What a team's top row says on its first two lines: its name, whatever its status (an
/// agent asleep or idle has its whole name there, as one at work does), and its task; one
/// with no task (asleep, its title gone, or idle at a bare prompt) its name on the second
/// line too, where an awake one's task is.
fn top_lines(a: &Agent) -> (String, Option<String>) {
    if a.kind == AgentKind::Pipeline {
        return (a.name.clone(), text::task(a));
    }
    distinct(full_title(a), text::task(a))
}

/// Line 1 and line 2 (`title`, `task`), the task only when it says something the title
/// doesn't: none when it's the title again or the start of it, and a title that's the start
/// of the task cut short (as `nex-host` shortens a name) gives way to the whole task.
fn distinct(title: String, task: Option<String>) -> (String, Option<String>) {
    let Some(task) = task else { return (title, None) };
    let norm = |s: &str| s.trim().trim_end_matches('\u{2026}').trim().to_lowercase();
    let (t, k) = (norm(&title), norm(&task));
    if t.starts_with(&k) {
        return (title, None);
    }
    if t.chars().count() >= 8 && k.starts_with(&t) {
        return (task, None);
    }
    (title, Some(task))
}

/// An agent's whole title, as `nex-host ls` gives it: what it's called, then its role in
/// brackets when that says something more (`Hello Agent (dev)`), never shortened.
fn full_title(a: &Agent) -> String {
    let label = a.label();
    match a.team.role.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(role) if role != label && !label.ends_with(&format!("({role})")) => format!("{label} ({role})"),
        _ => label,
    }
}

/// A pipeline's stage's badge: its status's, except for the stages in review (`reviewing`).
fn stage_badge(a: &Agent, reviewing: &HashSet<AgentKey>) -> Badge {
    if reviewing.contains(&a.pane) { Badge::InReview } else { badge_of(a.status) }
}

/// The stages of pipeline `g` in review: as many as its run says ([`text::in_review`]), the
/// ones finished the shortest while ([`Agent::finished`], which being looked at leaves be). A stage finishes its turn as it reports its work, and
/// the run takes the reports first come, first served, so the latest are the ones still
/// waiting; a plan that finished long ago, or a builder whose work was merged, isn't. One
/// that finished is Idle, or Done while no one has looked at it (and a stage with no pane
/// never is looked at).
fn in_review(g: &Group) -> HashSet<AgentKey> {
    let n = text::in_review(&g.lead);
    if n == 0 {
        return HashSet::new();
    }
    let mut idle: Vec<&Agent> = g
        .members
        .iter()
        .filter(|m| m.depth == 1 && !m.agent.team.sub && matches!(m.agent.status, Status::Idle | Status::Done))
        .map(|m| &*m.agent)
        .collect();
    idle.sort_by(|a, b| b.finished.cmp(&a.finished).then(a.pane.cmp(&b.pane)));
    idle.into_iter().take(n).map(|a| a.pane).collect()
}

/// A pipeline's step bar: [`Group::steps`] with each stage's badge.
fn step_bar(g: &Group, badge: &dyn Fn(&Agent) -> Badge) -> Vec<StepGroup> {
    let mut current_taken = false;
    g.steps()
        .iter()
        .map(|stages| {
            let badges: Vec<Badge> = stages.iter().map(|a| badge(a)).collect();
            let finished = badges.iter().filter(|b| matches!(b, Badge::Done | Badge::Idle | Badge::InReview)).count();
            let done = finished == badges.len();
            let current = !done && !current_taken;
            current_taken |= current;
            StepGroup { name: text::capitalized(step_of(&stages[0])), stages: badges, finished, done, current }
        })
        .collect()
}

/// A pipeline's meta: its folder, who started it, its tab.
fn pipeline_meta(a: &Agent, origin: Option<&Origin>) -> Vec<Meta> {
    let mut meta: Vec<Meta> = text::folder(a).map(Meta::Text).into_iter().collect();
    meta.push(match origin {
        Some(Origin::Agent { name, .. }) => Meta::From(name.clone()),
        _ => Meta::Shell,
    });
    meta.extend(a.tab.map(Meta::Tab));
    meta
}

/// Anyone else's meta: its kind, its worktree or folder, its tab, or (a team's top row,
/// `top`) where it is when no pane shows it; a member's says nothing of that, as most stages
/// run with no pane on them.
fn agent_meta(a: &Agent, top: bool) -> Vec<Meta> {
    let mut meta = vec![Meta::Text(a.kind.process().to_string())];
    match text::worktree(a) {
        Some((short, path)) => meta.push(Meta::Worktree { short, path }),
        None => meta.extend(text::folder(a).map(Meta::Text)),
    }
    match (a.tab, &a.source) {
        (Some(tab), _) => meta.push(Meta::Tab(tab)),
        (None, Source::Remote { pane: None, asleep, .. }) if top => meta.push(Meta::Text(if *asleep { "Asleep" } else { "Detached" }.into())),
        _ => {}
    }
    meta
}

/// The header's counts over the listed agents that aren't pipelines, each by its own status
/// (`review` is how many stages the runs say are in review).
fn header_counts(agents: &[Arc<Agent>], review: usize) -> Vec<(Badge, String)> {
    // As the tracker counts (the tab badge): no pipelines, and a sub-agent is its agent's work.
    let listed = || agents.iter().filter(|a| a.kind != AgentKind::Pipeline && !a.team.sub);
    let needs = listed().filter(|a| a.status == Status::NeedsYou).count();
    let working = listed().filter(|a| a.status == Status::Working).count();
    [
        (Badge::NeedsYou, needs, if needs == 1 { "1 needs you".to_string() } else { format!("{needs} need you") }),
        (Badge::Working, working, format!("{working} working")),
        (Badge::InReview, review, format!("{review} in review")),
    ]
    .into_iter()
    .filter(|(_, n, _)| *n > 0)
    .map(|(b, _, text)| (b, text))
    .collect()
}
