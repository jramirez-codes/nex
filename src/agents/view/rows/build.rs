//! Building the rows from the list of agents and the notes: each team's top row, its
//! members, then its Notes group ([`Rows::new`]).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::agents::group::{Board, Group, board};
use crate::agents::model::{Agent, AgentKey, Agents};
use crate::agents::view::paint::text;
use crate::agents::view::rows::describe::{
    agent_meta, badge_of, distinct, header_counts, host_tilde, in_review, pipeline_badge, pipeline_meta, run_badge, stage_badge, step_bar, top_lines,
};
use crate::agents::view::rows::run_ring::run_layer;
use crate::agents::view::rows::{Badge, Meta, NoteItem, NoteRow, Row, RowKind, Rows, Section, TeamSpan};
use crate::project_notes::Library;
use crate::project_notes::store::Identity;

impl Rows {
    /// `agents` as rows, with each standalone agent's folder's notes from `notes` (see the
    /// docs of `rows`).
    pub(in crate::agents::view) fn new(agents: &Agents, notes: &Library) -> Rows {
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
        rows.breathes = rows.rows.iter().any(|r| (r.badge == Badge::Working || r.run_ring == Some(Badge::Working)) && r.note.is_none());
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
        let branches = g.branches();
        let layer = run_layer(board, g, &branches, None);
        let badge = if g.is_pipeline() { pipeline_badge(g) } else { badge_of(lead.status) };
        self.rows.push(Row {
            agent: Arc::clone(lead),
            kind: if g.is_pipeline() { RowKind::Pipeline } else { RowKind::Agent },
            team,
            parent: None,
            level: 0,
            linked: false,
            last: false,
            badge: if layer.needs_you { Badge::NeedsYou } else { badge },
            run_ring: layer.ring,
            name,
            task,
            meta: if g.is_pipeline() { pipeline_meta(lead, board.origins.get(&lead.pane)) } else { agent_meta(lead, true) },
            steps,
            note: None,
        });
        for (i, (m, b)) in g.members.iter().zip(&branches).enumerate() {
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
            let layer = run_layer(board, g, &branches, Some(i));
            self.rows.push(Row {
                agent: Arc::clone(a),
                kind: RowKind::Sub,
                team,
                parent: Some(b.parent.map_or(top, |j| top + 1 + j)),
                level: b.level,
                linked: b.linked,
                last: b.last,
                badge: if layer.needs_you { Badge::NeedsYou } else { badge },
                run_ring: layer.ring,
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
            run_ring: None,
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
}
