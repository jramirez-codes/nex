//! The pane store: every pane's state in one map ([`Panes`], `App::panes`), as the kind it
//! is ([`Pane`]), with what panes asked for while painting ([`PaneRequest`]), the one way a
//! pane comes in ([`App::insert_pane`]) and goes ([`App::forget_pane`]), and typed lookups
//! for code that wants one kind. What differs by kind is a method on [`Pane`] here (its
//! label, folder, location, zoom, Escape, refresh) or on [`PaneKind`] (`crate::pane`), each
//! an exhaustive match, so a new kind is a compile error in these two files rather than
//! across the app. Painting (`draw/`) and restoring a session still match on kinds
//! themselves; key handling (`input/keyboard.rs`), the poll's refresh (`app/poll.rs`) and the
//! session file's kind names (`session/`) have methods here waiting for them.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Key, Modifiers, Pos2};

use crate::agents::{self, AgentsPane};
use crate::file_explorer::{self, FileExplorer};
use crate::git_diff::{self, GitDiff};
use crate::pane::{PaneId, PaneKind};
use crate::project_notes::pane::NotePane;
use crate::terminal::Terminal;
use crate::ui::icons;

use crate::app::App;
use crate::app::workspace::Location;

/// Every pane, by id. The lookups borrow only the store, not all of `App`.
#[derive(Default)]
pub(in crate::app) struct Panes {
    by_id: HashMap<PaneId, Pane>,
    /// What Changes panes last followed (`App::follow_focus`): a hash of the tabs' focus and
    /// the focused panes' places, so a frame where none of it moved skips the work.
    pub(in crate::app) followed: Option<u64>,
}

/// A pane, as the kind it is. Terminals, file explorers, Changes, Agents and note panes share the
/// pane id space and the split tree.
// A window has a handful of panes, each kept in place in the map: boxing the big kinds would
// only add an indirection.
#[allow(clippy::large_enum_variant)]
pub(in crate::app) enum Pane {
    Terminal(Terminal),
    Explorer(FileExplorer),
    Diff(GitDiff),
    Agents(AgentsPane),
    Note(NotePane),
}

/// What a pane asked for while painting (a terminal in some folder, a file shown in Files, a
/// jump to an agent), applied with the pending actions (`App::drain_pending`).
pub(in crate::app) enum PaneRequest {
    Explorer(file_explorer::Request),
    Diff(git_diff::Request),
    Agents(agents::Request),
    /// A code block's Run button in a note pane: the commands to run in the note's folder.
    RunCode(String),
}

/// How a pane zooms (pinch, Ctrl+wheel, Ctrl+= and Ctrl+-).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Zoom {
    /// It scales its own view ([`Pane::zoom_by`], [`Pane::reset_zoom`]): the file explorer.
    Own,
    /// Its font size (`App::pane_font`). A pinch sets any size when `smooth` (Changes and
    /// notes: they are laid out every frame anyway), else whole points (terminals: each size
    /// re-lays the grid).
    Font { smooth: bool },
    /// Not at all (Agents).
    Fixed,
}

impl Pane {
    /// `(title, process)` for the pane's tab and header, read every frame: a terminal's are
    /// borrowed from it (see [`Terminal::title`]).
    pub(in crate::app) fn label(&self) -> (Cow<'_, str>, &str) {
        match self {
            Pane::Terminal(t) => (Cow::Borrowed(t.title()), &t.process),
            Pane::Explorer(b) => (Cow::Owned(b.title()), icons::EXPLORER_PROCESS),
            Pane::Diff(d) => (Cow::Owned(d.title()), icons::DIFF_PROCESS),
            Pane::Agents(a) => (Cow::Owned(a.title()), icons::AGENTS_PROCESS),
            Pane::Note(n) => (Cow::Owned(n.title()), icons::NOTE_PROCESS),
        }
    }

    /// The folder the pane works in on this machine: the shell's cwd, or the folder a Files
    /// or Changes pane shows (`None` for one on an ssh host, for a note on another machine, and
    /// for Agents).
    pub(in crate::app) fn cwd(&self) -> Option<PathBuf> {
        match self {
            Pane::Terminal(t) => t.cwd.clone(),
            Pane::Explorer(b) => Some(b).filter(|b| b.transport().is_none()).map(|b| b.dir.clone()),
            Pane::Diff(d) => Some(d).filter(|d| d.transport().is_none()).map(|d| d.dir.clone()),
            Pane::Agents(_) => None,
            Pane::Note(n) => n.folder().is_local().then(|| n.dir().to_path_buf()),
        }
    }

    /// Where the pane works as it says itself: a Files or Changes pane's folder on its
    /// machine, a terminal's local cwd. A terminal in an `ssh` session is somewhere else,
    /// which only the app can tell (`App::pane_location`).
    pub(in crate::app) fn location(&self) -> Option<Location> {
        match self {
            Pane::Terminal(t) => t.cwd.clone().map(Location::local),
            Pane::Explorer(b) => Some(b.location()),
            Pane::Diff(d) => Some(d.location()),
            Pane::Agents(_) => None,
            Pane::Note(n) => n.folder().is_local().then(|| Location::local(n.dir().to_path_buf())),
        }
    }

    /// Whether Escape (or the system Back key) closes something open in the pane (a menu,
    /// a filter, a rename, a note's reading) rather than going back a tab.
    pub(in crate::app) fn escape_closes(&self) -> bool {
        match self {
            Pane::Explorer(b) => b.escape_closes(),
            Pane::Diff(d) => d.escape_closes(),
            Pane::Note(n) => n.reading().is_some() || n.finding(),
            Pane::Terminal(_) | Pane::Agents(_) => false,
        }
    }

    /// How the pane zooms.
    pub(in crate::app) fn zoom(&self) -> Zoom {
        match self {
            Pane::Explorer(_) => Zoom::Own,
            Pane::Diff(_) | Pane::Note(_) => Zoom::Font { smooth: true },
            Pane::Terminal(_) => Zoom::Font { smooth: false },
            Pane::Agents(_) => Zoom::Fixed,
        }
    }

    /// Scale a pane that zooms itself ([`Zoom::Own`]) by `factor`, about `at`; others ignore it.
    pub(in crate::app) fn zoom_by(&mut self, factor: f32, at: Option<Pos2>) {
        match self {
            Pane::Explorer(b) => b.zoom_by(factor, at),
            Pane::Terminal(_) | Pane::Diff(_) | Pane::Agents(_) | Pane::Note(_) => {}
        }
    }

    /// Back to the default scale, for a pane that zooms itself ([`Zoom::Own`]).
    pub(in crate::app) fn reset_zoom(&mut self) {
        match self {
            Pane::Explorer(b) => b.reset_zoom(),
            Pane::Terminal(_) | Pane::Diff(_) | Pane::Agents(_) | Pane::Note(_) => {}
        }
    }

    /// Re-read a listing pane (Files, Changes) if it's due; `false` for a pane that lists
    /// nothing. Called every poll while the pane is on screen.
    pub(in crate::app) fn refresh_if_stale(&mut self) -> bool {
        match self {
            Pane::Explorer(b) => b.refresh_if_stale(),
            Pane::Diff(d) => d.refresh_if_stale(),
            Pane::Note(n) => n.refresh_if_stale(),
            Pane::Terminal(_) | Pane::Agents(_) => return false,
        }
        true
    }

    /// A key for a pane that handles keys itself (Files, Changes, Agents); `false` for a
    /// terminal, whose keys the app encodes for the shell (or the search field).
    pub(in crate::app) fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        match self {
            Pane::Explorer(b) => {
                b.key(key, modifiers);
            }
            Pane::Diff(d) => {
                d.key(key, modifiers);
            }
            Pane::Agents(a) => {
                a.key(key, modifiers);
            }
            Pane::Note(n) => return n.key(key, modifiers),
            Pane::Terminal(_) => return false,
        }
        true
    }

    pub(in crate::app) fn kind(&self) -> PaneKind {
        match self {
            Pane::Terminal(_) => PaneKind::Terminal,
            Pane::Explorer(_) => PaneKind::Explorer,
            Pane::Diff(_) => PaneKind::Diff,
            Pane::Agents(_) => PaneKind::Agents,
            Pane::Note(_) => PaneKind::Note,
        }
    }

    pub(in crate::app) fn terminal(&self) -> Option<&Terminal> {
        if let Pane::Terminal(t) = self { Some(t) } else { None }
    }

    pub(in crate::app) fn terminal_mut(&mut self) -> Option<&mut Terminal> {
        if let Pane::Terminal(t) = self { Some(t) } else { None }
    }

    pub(in crate::app) fn explorer(&self) -> Option<&FileExplorer> {
        if let Pane::Explorer(b) = self { Some(b) } else { None }
    }

    pub(in crate::app) fn explorer_mut(&mut self) -> Option<&mut FileExplorer> {
        if let Pane::Explorer(b) = self { Some(b) } else { None }
    }

    pub(in crate::app) fn diff(&self) -> Option<&GitDiff> {
        if let Pane::Diff(d) = self { Some(d) } else { None }
    }

    pub(in crate::app) fn diff_mut(&mut self) -> Option<&mut GitDiff> {
        if let Pane::Diff(d) = self { Some(d) } else { None }
    }

    pub(in crate::app) fn agents(&self) -> Option<&AgentsPane> {
        if let Pane::Agents(a) = self { Some(a) } else { None }
    }

    pub(in crate::app) fn agents_mut(&mut self) -> Option<&mut AgentsPane> {
        if let Pane::Agents(a) = self { Some(a) } else { None }
    }

    pub(in crate::app) fn note(&self) -> Option<&NotePane> {
        if let Pane::Note(n) = self { Some(n) } else { None }
    }

    pub(in crate::app) fn note_mut(&mut self) -> Option<&mut NotePane> {
        if let Pane::Note(n) = self { Some(n) } else { None }
    }
}

impl Panes {
    /// Pane `id`, or `None` if it's gone.
    pub(in crate::app) fn get(&self, id: PaneId) -> Option<&Pane> {
        self.by_id.get(&id)
    }

    /// [`get`](Self::get), to change it.
    pub(in crate::app) fn get_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.by_id.get_mut(&id)
    }

    /// What pane `id` shows, or `None` if it's gone.
    pub(in crate::app) fn kind(&self, id: PaneId) -> Option<PaneKind> {
        self.get(id).map(Pane::kind)
    }

    /// The ids of every pane of `kind`.
    pub(in crate::app) fn ids(&self, kind: PaneKind) -> impl Iterator<Item = PaneId> + '_ {
        self.by_id.iter().filter(move |(_, p)| p.kind() == kind).map(|(&id, _)| id)
    }

    /// Whether any pane is of `kind`.
    pub(in crate::app) fn has(&self, kind: PaneKind) -> bool {
        self.ids(kind).next().is_some()
    }

    /// Terminal pane `id`, if it is one.
    pub(in crate::app) fn terminal(&self, id: PaneId) -> Option<&Terminal> {
        self.get(id)?.terminal()
    }

    pub(in crate::app) fn terminal_mut(&mut self, id: PaneId) -> Option<&mut Terminal> {
        self.get_mut(id)?.terminal_mut()
    }

    /// Whether pane `id` is a terminal.
    pub(in crate::app) fn is_terminal(&self, id: PaneId) -> bool {
        self.terminal(id).is_some()
    }

    /// Every terminal pane, with its id.
    pub(in crate::app) fn terminals(&self) -> impl Iterator<Item = (PaneId, &Terminal)> {
        self.by_id.iter().filter_map(|(&id, p)| Some((id, p.terminal()?)))
    }

    pub(in crate::app) fn terminals_mut(&mut self) -> impl Iterator<Item = (PaneId, &mut Terminal)> {
        self.by_id.iter_mut().filter_map(|(&id, p)| Some((id, p.terminal_mut()?)))
    }

    /// File-explorer pane `id`, if it is one.
    pub(in crate::app) fn explorer(&self, id: PaneId) -> Option<&FileExplorer> {
        self.get(id)?.explorer()
    }

    pub(in crate::app) fn explorer_mut(&mut self, id: PaneId) -> Option<&mut FileExplorer> {
        self.get_mut(id)?.explorer_mut()
    }

    /// Every file-explorer pane.
    pub(in crate::app) fn explorers(&self) -> impl Iterator<Item = &FileExplorer> {
        self.by_id.values().filter_map(Pane::explorer)
    }

    /// Every Changes pane, with its id.
    pub(in crate::app) fn diffs(&self) -> impl Iterator<Item = (PaneId, &GitDiff)> {
        self.by_id.iter().filter_map(|(&id, p)| Some((id, p.diff()?)))
    }

    /// Changes pane `id`, if it is one.
    pub(in crate::app) fn diff(&self, id: PaneId) -> Option<&GitDiff> {
        self.get(id)?.diff()
    }

    pub(in crate::app) fn diff_mut(&mut self, id: PaneId) -> Option<&mut GitDiff> {
        self.get_mut(id)?.diff_mut()
    }

    /// Agents pane `id`, if it is one.
    pub(in crate::app) fn agents(&self, id: PaneId) -> Option<&AgentsPane> {
        self.get(id)?.agents()
    }

    pub(in crate::app) fn agents_mut(&mut self, id: PaneId) -> Option<&mut AgentsPane> {
        self.get_mut(id)?.agents_mut()
    }

    /// Note pane `id`, if it is one.
    pub(in crate::app) fn note(&self, id: PaneId) -> Option<&NotePane> {
        self.get(id)?.note()
    }

    pub(in crate::app) fn note_mut(&mut self, id: PaneId) -> Option<&mut NotePane> {
        self.get_mut(id)?.note_mut()
    }

    /// Every note pane, with its id.
    pub(in crate::app) fn notes(&self) -> impl Iterator<Item = (PaneId, &NotePane)> {
        self.by_id.iter().filter_map(|(&id, p)| Some((id, p.note()?)))
    }

    pub(in crate::app) fn notes_mut(&mut self) -> impl Iterator<Item = (PaneId, &mut NotePane)> {
        self.by_id.iter_mut().filter_map(|(&id, p)| Some((id, p.note_mut()?)))
    }
}

impl App {
    /// A fresh id for a new pane.
    pub(in crate::app) fn alloc_pane_id(&mut self) -> PaneId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Keep `pane` as pane `id` (from [`alloc_pane_id`](Self::alloc_pane_id)), at its own
    /// zoom level `font_size` (`None`: the config's). Every pane comes in here.
    pub(in crate::app) fn insert_pane(&mut self, id: PaneId, pane: Pane, font_size: Option<f32>) {
        self.panes.by_id.insert(id, pane);
        if let Some(fs) = font_size {
            self.pane_fonts.insert(id, fs);
        }
    }

    /// [`insert_pane`](Self::insert_pane) under a fresh id, which it returns.
    pub(in crate::app) fn add_pane(&mut self, pane: Pane, font_size: Option<f32>) -> PaneId {
        let id = self.alloc_pane_id();
        self.add_pane_as(id, pane, font_size);
        id
    }

    /// [`insert_pane`](Self::insert_pane) under the given `id`, without touching the id
    /// counter (for a pane the session restore reserved an id for).
    pub(in crate::app) fn add_pane_as(&mut self, id: PaneId, pane: Pane, font_size: Option<f32>) {
        self.insert_pane(id, pane, font_size);
    }

    /// Drop everything kept for pane `id` (its state and its zoom level).
    pub(in crate::app) fn forget_pane(&mut self, id: PaneId) {
        self.panes.by_id.remove(&id);
        self.pane_fonts.remove(&id);
    }

    /// What pane `id` shows, or `None` if it's gone: for callers that need only the kind.
    pub(in crate::app) fn pane_kind(&self, id: PaneId) -> Option<PaneKind> {
        self.panes.kind(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_lookups_find_only_their_kind() {
        let mut panes = Panes::default();
        panes.by_id.insert(1, Pane::Agents(AgentsPane::new()));
        panes.by_id.insert(2, Pane::Explorer(FileExplorer::new(std::env::temp_dir())));
        assert_eq!(panes.kind(1), Some(PaneKind::Agents));
        assert!(panes.agents(1).is_some() && panes.explorer(1).is_none() && !panes.is_terminal(1));
        assert!(panes.explorer_mut(2).is_some() && panes.diff(2).is_none() && panes.agents_mut(2).is_none());
        assert_eq!(panes.ids(PaneKind::Explorer).collect::<Vec<_>>(), [2]);
        assert!(panes.has(PaneKind::Agents) && !panes.has(PaneKind::Diff));
        assert_eq!(panes.explorers().count(), 1);
        assert_eq!(panes.terminals().count(), 0);
        assert_eq!(panes.kind(3), None);
    }

    #[test]
    fn methods_answer_per_kind() {
        let dir = std::env::temp_dir();
        let mut files = Pane::Explorer(FileExplorer::new(dir.clone()));
        let mut agents = Pane::Agents(AgentsPane::new());
        assert_eq!(files.cwd(), Some(dir.clone()));
        assert_eq!(files.location().map(|l| l.dir), Some(dir));
        assert_eq!(files.label().1, icons::EXPLORER_PROCESS);
        assert_eq!(agents.label().1, icons::AGENTS_PROCESS);
        assert_eq!((agents.cwd(), agents.location().is_none()), (None, true));
        assert_eq!((files.zoom(), agents.zoom()), (Zoom::Own, Zoom::Fixed));
        assert!(!files.escape_closes() && !agents.escape_closes());
        assert!(files.refresh_if_stale() && !agents.refresh_if_stale());
        assert!(agents.key(Key::J, Modifiers::NONE) && files.key(Key::Escape, Modifiers::NONE));
        // Zooming a pane that doesn't zoom itself is a no-op, not a panic.
        agents.zoom_by(2.0, None);
        agents.reset_zoom();
    }
}
