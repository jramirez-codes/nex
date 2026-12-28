//! Building the rows from the list of agents and the notes: each team's top row, its
//! members, then its Notes group ([`Rows::new`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::agents::group::{Board, Group, board};
use crate::agents::model::{Agent, Agents};
use crate::agents::view::paint::text;
use crate::agents::view::rows::blob::blob;
use crate::agents::view::rows::describe::{
    agent_meta, badge_of, distinct, header_counts, in_review, pipeline_badge, pipeline_meta, run_badge, stage_badge, step_bar, top_lines,
};
use crate::agents::view::rows::{Badge, Row, RowKind, Rows, Section, TeamSpan};
use crate::project_notes::Library;

impl Rows {
    /// `agents` as rows, with each standalone agent's folder's notes from `notes` (see the
    /// docs of `rows`).
    pub(in crate::agents::view) fn new(agents: &Agents, notes: &Library) -> Rows {
        let board = board(agents, |a| top_lines(a).0);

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
        rows.breathes = rows.rows.iter().any(|r| r.blob.is_some() || (r.badge == Badge::Working && r.note.is_none()));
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
        let branches = g.branches();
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
            blob: blob(board, g, &branches, None),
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
            self.rows.push(Row {
                agent: Arc::clone(a),
                kind: RowKind::Sub,
                team,
                parent: Some(b.parent.map_or(top, |j| top + 1 + j)),
                level: b.level,
                linked: b.linked,
                last: b.last,
                badge,
                blob: blob(board, g, &branches, Some(i)),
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
}
