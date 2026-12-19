//! The Agents pane: every coding agent running in nex at a glance. One card per Claude Code
//! or Codex pane, grouped by what it's doing (needs you, done, working, idle), with how long it
//! has been at it. Clicking a card (or Enter) jumps to the agent's pane. An agent on an ssh
//! host that started others, or a pipeline, is one card for its whole team: its helpers show
//! as capsules (a pipeline's as steps), and open into a list inside the card, the ones that
//! need you first (a helper changing state glides to its new place). There each helper is a
//! row: its tag (`Build-01`: what it's for and which one) and the task its
//! terminal's title says it's on, live, over its folder. A sub-agent (Claude Code's or
//! Codex's) is drawn and works as a pipeline's stage does: clicking its row or capsule (or
//! Enter / Space on it) opens a terminal tab following its transcript (read-only), and
//! focuses that tab the next time. A pipeline's card says how its run
//! stands (`Feature · 2 building · 1 in review`) over the last thing that happened, from the
//! title `nex-host pipe` gives its terminal. The agents on screen (in the terminal tab you're
//! on, or go back to) say so: a "Viewing" pill and an accent ring, strongest for the one in
//! the focused pane ([`model::Viewing`]).
//!
//! `model` (which panes are agents and what they're doing), `local` (the agent CLIs,
//! `nex_host::clis`, as they run in this machine's panes), `group` (teams), `motion` (how
//! cards, rows and capsules move), `view` (drawing and the mouse), `notify` (the Agents tab's
//! badge, and when to send a system notification), and here: the pane's state and keys. The app keeps one [`model::Tracker`] for every Agents pane, updated with the
//! process poll. Its agents are shared (`Arc`) down to the cards, and the teams made from
//! them are kept until the list changes: a frame copies none of them.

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

pub struct AgentsPane {
    /// The highlighted card's key.
    pub selected: Option<AgentKey>,
    /// What the pane asked for while painting, drained by the app.
    pub requests: Vec<Request>,
    /// Where the pane was opened from, for focus to return to when it closes.
    pub origin: Option<PaneId>,
    scroll: ScrollView,
    /// What the arrow keys move through, as drawn last frame in reading order: each card,
    /// and an open team's helpers after it (content coordinates).
    targets: Vec<(AgentKey, Rect)>,
    /// The open teams, by their top row's key.
    expanded: HashSet<AgentKey>,
    /// Each team member's (and lead's) lead, as of last frame.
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
            expanded: HashSet::new(),
            team_of: HashMap::new(),
            view: view::ViewState::new(),
        }
    }

    pub fn title(&self) -> String {
        "Agents".into()
    }

    /// Arrow keys (and j / k / h / l) move the highlight, Enter jumps to the agent, Space
    /// opens or closes a team (on a sub-agent's row, or anything else: jumps to it, a
    /// sub-agent's being its tab), Delete stops one on an ssh host (after asking).
    /// Returns whether the key was used.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if modifiers.command || modifiers.alt || modifiers.ctrl {
            return false;
        }
        let selected = self.selected.filter(|p| self.targets.iter().any(|(t, _)| t == p));
        if let Some(nav) = NavKey::from(key, modifiers) {
            match nav {
                NavKey::Down => self.move_vertically(true),
                NavKey::Up => self.move_vertically(false),
                NavKey::Right => self.move_by(1),
                NavKey::Left => self.move_by(-1),
                NavKey::Home => self.move_by(isize::MIN),
                NavKey::End => self.move_by(isize::MAX),
                NavKey::Activate => {
                    if let Some(pane) = selected {
                        self.jump(pane);
                    }
                }
                NavKey::PageUp | NavKey::PageDown | NavKey::Back => return false,
            }
            return true;
        }
        match key {
            Key::Space if selected.is_some_and(|p| self.team_of.contains_key(&p) && !matches!(p, AgentKey::Sub(_))) => {
                if let Some(lead) = selected.and_then(|p| self.team_of.get(&p).copied()) {
                    self.toggle_team(lead);
                }
            }
            Key::Space => {
                if let Some(pane) = selected {
                    self.jump(pane);
                }
            }
            Key::Delete | Key::Backspace => {
                if let Some(pane) = selected {
                    self.requests.push(Request::Dismiss(pane));
                }
            }
            _ => return false,
        }
        true
    }

    /// The card (or helper row) drawn highlighted when the pane has focus: the selected one,
    /// unless it was jumped to since a key last moved the highlight.
    pub fn highlighted(&self) -> Option<AgentKey> {
        self.selected.filter(|_| !self.view.jumped)
    }

    /// Highlight `pane` and ask to jump to its agent. The highlight isn't drawn again until a
    /// key moves it: you went to that agent, so its card isn't ringed when you come back.
    fn jump(&mut self, pane: AgentKey) {
        self.selected = Some(pane);
        self.view.jumped = true;
        self.requests.push(Request::Focus(pane));
    }

    /// Open or close the team `lead` leads. Closing it moves the highlight from a helper up
    /// to the team's card.
    fn toggle_team(&mut self, lead: AgentKey) {
        if !self.expanded.insert(lead) {
            self.expanded.remove(&lead);
        }
        if !self.expanded.contains(&lead) && self.selected.is_some_and(|s| self.team_of.get(&s) == Some(&lead)) {
            self.selected = Some(lead);
        }
        self.view.reveal_selection = true;
        self.view.jumped = false;
    }

    /// Next or previous in reading order (`isize::MIN` / `MAX`: first or last).
    fn move_by(&mut self, step: isize) {
        if self.targets.is_empty() {
            return;
        }
        let last = self.targets.len() as isize - 1;
        let at = self.selected.and_then(|p| self.targets.iter().position(|(o, _)| *o == p));
        let next = match (at, step) {
            (_, isize::MIN) => 0,
            (_, isize::MAX) => last,
            (None, s) if s < 0 => last,
            (None, _) => 0,
            (Some(i), s) => (i as isize + s).clamp(0, last),
        };
        self.selected = Some(self.targets[next as usize].0);
        self.view.reveal_selection = true;
        self.view.jumped = false;
    }

    /// The nearest card or helper row below (or above) the highlighted one, the closest to
    /// it sideways among those: cards on a grid, and full-width teams, alike.
    fn move_vertically(&mut self, down: bool) {
        let Some(&(_, cur)) = self.selected.and_then(|p| self.targets.iter().find(|(o, _)| *o == p)) else {
            return self.move_by(if down { 1 } else { -1 });
        };
        let beyond = |r: &Rect| if down { r.top() >= cur.bottom() - 0.5 } else { r.bottom() <= cur.top() + 0.5 };
        let row_edge = |r: &Rect| if down { r.top() } else { -r.bottom() };
        let candidates: Vec<&(AgentKey, Rect)> = self.targets.iter().filter(|(_, r)| beyond(r)).collect();
        let Some(nearest) = candidates.iter().map(|(_, r)| row_edge(r)).min_by(f32::total_cmp) else { return };
        let best = candidates
            .iter()
            .filter(|(_, r)| (row_edge(r) - nearest).abs() < 1.0)
            .min_by(|(_, a), (_, b)| (a.center().x - cur.center().x).abs().total_cmp(&(b.center().x - cur.center().x).abs()));
        if let Some((p, _)) = best {
            self.selected = Some(*p);
            self.view.reveal_selection = true;
            self.view.jumped = false;
        }
    }
}
