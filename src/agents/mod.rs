//! The Agents pane: every coding agent running in nex at a glance, as one list in the style
//! of a sidebar. Pipelines come first (every pipeline run, with its steps), then the agents
//! on their own by what they're doing (needs you, working, idle, done), each with how long it
//! has been at it. Clicking a row (or Enter) jumps to the agent's pane. An agent on an ssh
//! host that started others, or a pipeline, is a team: its top row, and its members (a
//! pipeline's stages, helpers, sub-agents) hanging off it by tree connectors, which the
//! chevron (or Space) opens and closes. A sub-agent (Claude Code's or Codex's) works as a
//! pipeline's stage does: its row opens a terminal tab following its transcript (read-only),
//! and focuses that tab the next time. An agent that started pipelines has a link under its
//! row to each, which moves the selection to that pipeline's row and flashes it. The agents
//! on screen (in the terminal tab you're on, or go back to) say so in their row's `Tab N`
//! ([`model::Viewing`]), and a closed team opens when one of its members comes into view.
//!
//! `model` (which panes are agents and what they're doing), `local` (the agent CLIs,
//! `nex_host::clis`, as they run in this machine's panes), `group` (teams, and the board
//! that sorts them), `motion` (how rows, headers and connectors glide, fade and flash),
//! `view` (the rows, their layout, drawing and the mouse), `notify` (the Agents tab's badge,
//! and when to send a system notification), and here: the pane's state and keys. The app
//! keeps one [`model::Tracker`] for every Agents pane, updated with the process poll. Its
//! agents are shared (`Arc`) down to the rows, which are made again only when the list
//! changes: a frame copies none of them.
//!
//! The keys move through the pane's stops, as drawn last frame in reading order: each shown
//! row, then each of its links ([`Target`]).

mod group;
pub mod local;
pub mod model;
mod motion;
pub mod notify;
mod view;
pub use view::PaintArgs;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use egui::{Key, Modifiers, Rect};

use crate::agents::model::AgentKey;
use crate::pane::PaneId;
use crate::ui::nav::NavKey;
use crate::ui::scroll::ScrollView;

/// What the pane asks the app for (it can't move focus itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Show this agent's pane: switch to its tab and focus it (for an agent on an ssh host
    /// that no pane shows, open one on it; for a sub-agent, its transcript's tab).
    Focus(AgentKey),
    /// `Delete` on this agent: for one on an ssh host, stop it (after asking).
    Dismiss(AgentKey),
}

/// Something the keys can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// A row, by its agent's key.
    Row(AgentKey),
    /// The link under `row` to the pipeline `pipeline`.
    Link { row: AgentKey, pipeline: AgentKey },
}

pub struct AgentsPane {
    /// The highlighted row's key.
    pub selected: Option<AgentKey>,
    /// What the pane asked for while painting, drained by the app.
    pub requests: Vec<Request>,
    /// Where the pane was opened from, for focus to return to when it closes.
    pub origin: Option<PaneId>,
    scroll: ScrollView,
    /// What the keys move through, as drawn last frame in reading order: each shown row, then
    /// each of its links, with the row's rect (content coordinates).
    targets: Vec<(Target, Rect)>,
    /// When the keyboard is on one of the selected row's links: that link's pipeline.
    link: Option<AgentKey>,
    /// The open teams, by their top row's key.
    expanded: HashSet<AgentKey>,
    /// Each row's team's top row's key, for the rows of teams (a top row's own), as of the
    /// last list.
    team_of: HashMap<AgentKey, AgentKey>,
    view: view::ViewState,
}

impl Default for AgentsPane {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentsPane {
    pub fn new() -> AgentsPane {
        AgentsPane {
            selected: None,
            requests: Vec::new(),
            origin: None,
            scroll: ScrollView::default(),
            targets: Vec::new(),
            link: None,
            expanded: HashSet::new(),
            team_of: HashMap::new(),
            view: view::ViewState::new(),
        }
    }

    pub fn title(&self) -> String {
        "Agents".into()
    }

    /// Arrow keys (and j / k / h / l) move through the rows and their links, Home and End to
    /// the first and last. Enter jumps to the agent (on a link: to the pipeline's row), Space
    /// opens or closes a team (on a link it follows it, and on a sub-agent's row, or any
    /// other, it jumps, a sub-agent's being its tab), Delete stops one on an ssh host (after
    /// asking). Returns whether the key was used.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if modifiers.command || modifiers.alt || modifiers.ctrl {
            return false;
        }
        let selected = self.selected.filter(|p| self.targets.iter().any(|(t, _)| *t == Target::Row(*p)));
        let link = selected.and(self.link);
        if let Some(nav) = NavKey::from(key, modifiers) {
            match nav {
                NavKey::Down | NavKey::Right => self.move_by(1),
                NavKey::Up | NavKey::Left => self.move_by(-1),
                NavKey::Home => self.move_by(isize::MIN),
                NavKey::End => self.move_by(isize::MAX),
                NavKey::Activate => match (selected, link) {
                    (_, Some(pipeline)) => self.follow(pipeline),
                    (Some(pane), None) => self.jump(pane),
                    _ => {}
                },
                NavKey::PageUp | NavKey::PageDown | NavKey::Back => return false,
            }
            return true;
        }
        match key {
            Key::Space => match (selected, link) {
                (_, Some(pipeline)) => self.follow(pipeline),
                (Some(pane), None) if !matches!(pane, AgentKey::Sub(_)) && self.team_of.contains_key(&pane) => {
                    if let Some(lead) = self.team_of.get(&pane).copied() {
                        self.toggle_team(lead);
                    }
                }
                (Some(pane), None) => self.jump(pane),
                _ => {}
            },
            Key::Delete | Key::Backspace => {
                if let (Some(pane), None) = (selected, link) {
                    self.requests.push(Request::Dismiss(pane));
                }
            }
            _ => return false,
        }
        true
    }

    /// The row drawn highlighted when the pane has focus: the selected one, unless it was
    /// jumped to since a key last moved the highlight.
    pub fn highlighted(&self) -> Option<AgentKey> {
        self.selected.filter(|_| !self.view.jumped)
    }

    /// Highlight `pane` and ask to jump to its agent. The highlight isn't drawn again until a
    /// key moves it: you went to that agent, so its row isn't highlighted when you come back.
    fn jump(&mut self, pane: AgentKey) {
        self.selected = Some(pane);
        self.link = None;
        self.view.jumped = true;
        self.requests.push(Request::Focus(pane));
    }

    /// Follow a link to `pipeline`: select its row, scroll it into view and flash it.
    fn follow(&mut self, pipeline: AgentKey) {
        if !self.targets.iter().any(|(t, _)| *t == Target::Row(pipeline)) {
            return;
        }
        self.selected = Some(pipeline);
        self.link = None;
        self.view.reveal_selection = true;
        self.view.jumped = false;
        self.view.follow = Some(pipeline);
    }

    /// Open or close the team `lead` leads. Closing it moves the highlight from a member up
    /// to the team's top row.
    fn toggle_team(&mut self, lead: AgentKey) {
        if !self.expanded.insert(lead) {
            self.expanded.remove(&lead);
        }
        if !self.expanded.contains(&lead) && self.selected.is_some_and(|s| self.team_of.get(&s) == Some(&lead)) {
            self.selected = Some(lead);
            self.link = None;
        }
        self.view.reveal_selection = true;
        self.view.jumped = false;
    }

    /// Next or previous stop in reading order (`isize::MIN` / `MAX`: first or last).
    fn move_by(&mut self, step: isize) {
        if self.targets.is_empty() {
            return;
        }
        let last = self.targets.len() as isize - 1;
        let at = self.stop();
        let next = match (at, step) {
            (_, isize::MIN) => 0,
            (_, isize::MAX) => last,
            (None, s) if s < 0 => last,
            (None, _) => 0,
            (Some(i), s) => (i as isize + s).clamp(0, last),
        };
        match self.targets[next as usize].0 {
            Target::Row(row) => (self.selected, self.link) = (Some(row), None),
            Target::Link { row, pipeline } => (self.selected, self.link) = (Some(row), Some(pipeline)),
        }
        self.view.reveal_selection = true;
        self.view.jumped = false;
    }

    /// Where the keyboard is among the targets.
    fn stop(&self) -> Option<usize> {
        let row = self.selected?;
        let at = match self.link {
            Some(pipeline) => Target::Link { row, pipeline },
            None => Target::Row(row),
        };
        self.targets.iter().position(|(t, _)| *t == at)
    }
}
