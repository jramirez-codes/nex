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
//! A standalone agent's card (local, or on an ssh host whose notes are listed; never a pipeline's) ends with a foldable Notes group, even when its folder has no notes yet (the
//! Notes row, its folders and notes, `+ New note`): open by default on the card whose agent is on
//! screen, and folded on the others; folding one folds the folder's group on every card (kept
//! here for the session, [`AgentsPane`]'s `notes_open`). A click, or Enter or Space, on a note
//! asks the app to open it ([`Request::OpenNote`]), on `+ New note` to make one
//! ([`Request::NewNote`]), on the Notes row folds it. With `agents-same-tab-key` held, a click
//! on a note or an agent opens it in the tab on screen ([`Request::InThisTab`]). The notes' folders are rows nested as
//! on disk, open until a click closes them (on every card of that notes folder); a note's ⋮
//! menu moves it to another or deletes it.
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
use crate::config::SameTabKey;
use crate::pane::PaneId;
use crate::ui::motion::scroll::ScrollView;
use crate::ui::nav::NavKey;

/// What the pane asks the app for (it can't move focus itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Show this agent's pane: switch to its tab and focus it (for an agent on an ssh host
    /// that no pane shows, open one on it; for a sub-agent, its transcript's tab).
    Focus(AgentKey),
    /// `Delete` on this agent (the key, or its menu's `Delete agent…`): end it, after asking.
    Dismiss(AgentKey),
    /// `Spawn sub-agent` on this agent, one `nex-host` keeps: start another of its CLI under
    /// it, in its folder and on its machine, and open a tab on that one.
    SpawnSub(AgentKey),
    /// Open note `file` of folder `folder` in a tab of its own, or focus the pane already
    /// showing it.
    OpenNote { folder: crate::project_notes::Folder, file: String },
    /// Make a note `Untitled` in folder `folder`, open it as [`Request::OpenNote`] does, with
    /// the caret in its title.
    NewNote { folder: crate::project_notes::Folder },
    /// A [`Focus`](Request::Focus), [`OpenNote`](Request::OpenNote) or
    /// [`NewNote`](Request::NewNote), but in the tab on screen: what is open in another tab
    /// moves here, what isn't open is split into it.
    InThisTab(Box<Request>),
    /// `Delete` on a note row: delete note `file` of `folder` (after asking), `title` being
    /// what the row calls it and `identity` which note it showed.
    DeleteNote { folder: crate::project_notes::Folder, file: String, title: String, identity: crate::project_notes::store::Identity },
    /// `Move to folder…` on a note row: ask which folder, then move note `file` of `folder`
    /// there. The fields are [`Request::DeleteNote`]'s.
    MoveNote { folder: crate::project_notes::Folder, file: String, title: String, identity: crate::project_notes::store::Identity },
}

/// Something the keys can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// A row, by its agent's key.
    Row(AgentKey),
}

pub struct AgentsPane {
    /// Where the keyboard is: the row the next key starts from (at first, the first one).
    /// Clicks move it silently: it's drawn highlighted only once a key moves it (see
    /// [`AgentsPane::highlighted`]).
    pub selected: Option<AgentKey>,
    /// What the pane asked for while painting, drained by the app.
    pub requests: Vec<Request>,
    /// Where the pane was opened from, for focus to return to when it closes.
    pub origin: Option<PaneId>,
    /// The key that, held while clicking, opens the row in the tab on screen. The app sets it
    /// before each paint.
    pub same_tab_key: SameTabKey,
    scroll: ScrollView,
    /// What the keys move through, as drawn last frame in reading order: each shown row,
    /// with its rect (content coordinates).
    targets: Vec<(Target, Rect)>,
    /// The open teams, by their top row's key.
    expanded: HashSet<AgentKey>,
    /// Which folders' Notes groups are open, as the user left them (a folder not here is open
    /// on the card whose agent is on screen, folded on the others).
    notes_open: HashMap<crate::project_notes::Folder, bool>,
    /// Each row's team's top row's key, for the rows of teams (a top row's own), as of the
    /// last list.
    team_of: HashMap<AgentKey, AgentKey>,
    /// The folders of notes the user closed, by notes folder and path (the others are open):
    /// kept for the session.
    folders_closed: HashSet<(crate::project_notes::Folder, String)>,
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
            same_tab_key: SameTabKey::default(),
            scroll: ScrollView::default(),
            targets: Vec::new(),
            expanded: HashSet::new(),
            notes_open: HashMap::new(),
            team_of: HashMap::new(),
            folders_closed: HashSet::new(),
            view: view::ViewState::new(),
        }
    }

    pub fn title(&self) -> String {
        "Agents".into()
    }

    /// Arrow keys (and j / k / h / l) move through the rows, Home and End to the first and
    /// last. Enter jumps to the agent, Space opens or closes a team (on a sub-agent's row, or
    /// any other, it jumps, a sub-agent's being its tab), Delete ends an agent (one on an ssh
    /// host, one `nex-host` keeps here, or one in a plain local pane) or deletes a note (after
    /// asking). Delete acts only on a row seen to be highlighted: where
    /// a click left the keyboard doesn't show, so there it does nothing, and a highlighted row
    /// scrolled out of view is only scrolled back (the next Delete acts). Returns whether the
    /// key was used.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if modifiers.command || modifiers.alt || modifiers.ctrl {
            return false;
        }
        let selected = self.selected.filter(|p| self.targets.iter().any(|(t, _)| *t == Target::Row(*p)));
        if let Some(nav) = NavKey::from(key, modifiers) {
            match nav {
                NavKey::Down | NavKey::Right => self.move_by(1),
                NavKey::Up | NavKey::Left => self.move_by(-1),
                NavKey::Home => self.move_by(isize::MIN),
                NavKey::End => self.move_by(isize::MAX),
                NavKey::Activate => {
                    if let Some(pane) = selected {
                        self.activate(pane);
                    }
                }
                NavKey::PageUp | NavKey::PageDown | NavKey::Back => return false,
            }
            return true;
        }
        match key {
            Key::Space => match selected {
                Some(pane) if !matches!(pane, AgentKey::Sub(_)) && self.team_of.contains_key(&pane) && !self.view.note_rows.contains_key(&pane) => {
                    if let Some(lead) = self.team_of.get(&pane).copied() {
                        self.toggle_team(lead);
                    }
                }
                Some(pane) => self.activate(pane),
                None => {}
            },
            Key::Delete | Key::Backspace => {
                if let Some(pane) = selected.filter(|_| self.view.keyed) {
                    if self.stop_in_view() {
                        let request = self.delete_note_request(pane).unwrap_or(Request::Dismiss(pane));
                        self.requests.push(request);
                    } else {
                        self.view.reveal_selection = true;
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The app couldn't move the focus for the last jump (it found nothing to show or open):
    /// the jump is over, and the glass goes back to the focused pane's agent.
    pub fn jump_missed(&mut self) {
        self.view.jumping = None;
    }

    /// The row the selection's glass is held on after a jump, while it is (for tests).
    #[cfg(test)]
    pub fn jumping(&self) -> Option<AgentKey> {
        self.view.jumping.map(|j| j.to)
    }

    /// The row drawn highlighted for the keyboard: the selected one, from when a key moves
    /// there until the next click in the pane or jump.
    pub fn highlighted(&self) -> Option<AgentKey> {
        self.selected.filter(|_| self.view.keyed)
    }

    /// Puts the keyboard's highlight on `key`, as moving there with the arrow keys does.
    #[cfg(test)]
    pub fn highlight(&mut self, key: AgentKey) {
        self.selected = Some(key);
        self.view.keyed = true;
    }

    /// Opens the card `key` is in, so its row shows: a nested helper's lead's.
    pub fn unfold(&mut self, key: AgentKey) {
        self.expanded.insert(self.team_of.get(&key).copied().unwrap_or(key));
    }

    /// What Enter (or Space on a row that isn't a team's) does on `key`: a notes row does as a
    /// click on it does, any other row jumps to its agent.
    fn activate(&mut self, key: AgentKey) {
        if !self.note_click(key) {
            self.jump(key);
        }
    }

    /// A click (or Enter or Space) on `key`, if it's a notes row (else `false`): the Notes row
    /// folds its group, a folder's row its folder, a note asks the app to open it, `+ New note`
    /// to make one. The keyboard goes to the row; whether it's drawn highlighted is left as it
    /// was.
    fn note_click(&mut self, key: AgentKey) -> bool {
        use view::NoteItem;
        let Some(note) = self.view.note_rows.get(&key).cloned() else { return false };
        self.selected = Some(key);
        match note.item {
            NoteItem::Group { .. } => {
                let open = self.view.open.contains(&key);
                self.notes_open.insert(note.folder, !open);
                self.view.reveal_selection = true;
            }
            // Selected above, so closing over the selected row leaves the folder's selected.
            NoteItem::Folder { path, .. } => {
                let of = (note.folder, path);
                if self.view.open.contains(&key) {
                    self.folders_closed.insert(of);
                } else {
                    self.folders_closed.remove(&of);
                }
                self.view.reveal_selection = true;
            }
            NoteItem::Note { file, .. } => self.requests.push(Request::OpenNote { folder: note.folder, file }),
            NoteItem::New => self.requests.push(Request::NewNote { folder: note.folder }),
        }
        true
    }

    /// Put the keyboard on `pane` and ask to jump to its agent. It isn't drawn highlighted until
    /// a key moves it: you went to that agent, so its row isn't highlighted when you come back.
    fn jump(&mut self, pane: AgentKey) {
        self.selected = Some(pane);
        self.view.jumped_to(pane);
        self.requests.push(Request::Focus(pane));
    }

    /// What was asked for since there were `asked` requests is to open in the tab on screen.
    fn ask_for_this_tab(&mut self, asked: usize) {
        for request in &mut self.requests[asked..] {
            *request = Request::InThisTab(Box::new(request.clone()));
        }
    }

    /// Open or close the team `lead` leads. Closing it moves the keyboard from a member up to
    /// the team's top row; whether it's drawn highlighted is left as it was.
    fn toggle_team(&mut self, lead: AgentKey) {
        if !self.expanded.insert(lead) {
            self.expanded.remove(&lead);
        }
        if !self.expanded.contains(&lead) && self.selected.is_some_and(|s| self.team_of.get(&s) == Some(&lead)) {
            self.selected = Some(lead);
        }
        self.view.reveal_selection = true;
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
        let Target::Row(row) = self.targets[next as usize].0;
        self.selected = Some(row);
        self.view.reveal_selection = true;
        self.view.keyed = true;
        self.view.jumping = None;
    }

    /// Whether the keyboard's row shows in the list as last drawn: at least half of it (or of
    /// the list's height, for a row taller than that), below the notices.
    fn stop_in_view(&self) -> bool {
        let Some(body_h) = self.view.body_h else { return true };
        let Some((_, r)) = self.stop().and_then(|i| self.targets.get(i)) else { return false };
        let (top, view_h) = (r.top() - self.scroll.pos, body_h - self.view.inset);
        let shown = (top + r.height()).min(view_h) - top.max(0.0);
        shown >= r.height().min(view_h) * 0.5
    }

    /// Where the keyboard is among the targets.
    fn stop(&self) -> Option<usize> {
        let row = self.selected?;
        self.targets.iter().position(|(t, _)| *t == Target::Row(row))
    }
}
