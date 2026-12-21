//! Bringing the last session back (`restore-session`): the window's tabs, split trees and
//! folders are snapshotted to `crate::session` while nex runs and on exit, and rebuilt on
//! the first frame of the next plain launch. Restored terminals start a fresh shell and type
//! in what was running in it (Claude Code resumes its conversation).
//!
//! Restoring is lazy: before the first frame only the tab being shown gets its panes. Every
//! pane id and tab id is reserved up front, in the order an eager restore would hand them out,
//! so the layout, the ids and the session file come out the same once everything is built.
//! The other tabs' panes (`Pending`) are opened two a frame by [`App::session_frame`], or all
//! at once the moment the user shows their tab. Until a pane is opened, a snapshot describes it
//! from its saved state.
//!
//! Autosaving keeps the UI thread to taking the snapshot: the resume ids agent panes need are
//! read from disk, and the JSON built, compared and written, on a `jobs::Job` thread (see
//! [`write_autosave`]).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::app::workspace::layout::Node;
use crate::pane::{PaneId, PaneKind};
use crate::session::{self, PaneNode, PaneState, Session, TabState};

use crate::app::workspace::Location;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tab::Tab;
use crate::app::workspace::tab_set::TabSet;
use crate::app::{App, PANE_GAP};
use crate::jobs::{Job, Wake};

/// How soon after the user typed into a pane its shell exiting counts as the user's.
const USER_EXIT_WINDOW: Duration = Duration::from_secs(3);

/// The folder a restored pane opens in: its saved one if it still exists, else home.
fn restore_dir(cwd: Option<&PathBuf>) -> PathBuf {
    cwd.filter(|d| d.is_dir()).cloned().or_else(crate::platform::home_dir).unwrap_or_else(|| PathBuf::from("/"))
}

/// The saved tree with each leaf's index (in `leaves` order) for its id, to lay it out.
fn shape(node: &PaneNode, next: &mut PaneId) -> Node {
    match node {
        PaneNode::Leaf(_) => {
            *next += 1;
            Node::Leaf(*next - 1)
        }
        PaneNode::Split { axis, ratio, a, b } => Node::Split { axis: *axis, ratio: *ratio, a: Box::new(shape(a, next)), b: Box::new(shape(b, next)) },
    }
}

/// The saved tree with leaf `i` as pane `ids[i]`; a leaf that didn't open is left out and its
/// sibling takes the split's place.
fn build(node: &PaneNode, ids: &[Option<PaneId>], next: &mut usize) -> Option<Node> {
    match node {
        PaneNode::Leaf(_) => {
            *next += 1;
            ids[*next - 1].map(Node::Leaf)
        }
        PaneNode::Split { axis, ratio, a, b } => match (build(a, ids, next), build(b, ids, next)) {
            (Some(a), Some(b)) => Some(Node::Split { axis: *axis, ratio: *ratio, a: Box::new(a), b: Box::new(b) }),
            (one, other) => one.or(other),
        },
    }
}

/// The pane for saved leaf `want`, or the nearest one that opened (the earlier on a tie).
fn nearest_open(ids: &[Option<PaneId>], want: usize) -> Option<PaneId> {
    ids.iter().enumerate().filter_map(|(i, id)| id.map(|id| (i.abs_diff(want), id))).min_by_key(|&(d, _)| d).map(|(_, id)| id)
}

/// The saved tabs in the order an eager restore builds them (the terminal tabs, then the
/// Files tab): the order pane ids and tab ids are handed out in.
fn saved_tabs(s: &Session) -> Vec<&TabState> {
    s.tabs.iter().chain(&s.explorer).collect()
}

/// Which of [`saved_tabs`] shows first: the Files tab when it was showing (or is all there is),
/// else the active terminal tab.
fn shown_saved_tab(s: &Session) -> usize {
    if s.explorer.is_some() && (s.explorer_active || s.tabs.is_empty()) { s.tabs.len() } else { s.active.min(s.tabs.len().saturating_sub(1)) }
}

/// [`saved_tabs`] indices in the order their panes open: the shown tab, then the rest as they were.
fn opening_order(s: &Session) -> Vec<usize> {
    let shown = shown_saved_tab(s);
    std::iter::once(shown).chain((0..s.tabs.len() + usize::from(s.explorer.is_some())).filter(|&i| i != shown)).collect()
}

/// Where the first shell `restore_session` starts goes (for `Terminal::spawn_early`), or
/// `None` if the session has no terminal panes at all. It is the first terminal to open: the
/// shown tab's first, else the next tab's.
pub fn first_shell_dir(s: &Session) -> Option<PathBuf> {
    let tabs = saved_tabs(s);
    opening_order(s).into_iter().flat_map(|i| tabs[i].root.leaves()).find(|p| p.kind == PaneKind::Terminal).map(|p| restore_dir(p.cwd.as_ref()))
}

/// How many of the other tabs' panes open on a frame.
const RESTORE_PANES_PER_FRAME: usize = 2;

/// A saved pane waiting to be opened under its reserved id.
struct PendingPane {
    id: PaneId,
    state: PaneState,
    /// The card it is sized for, in the saved layout.
    card: egui::Rect,
}

/// A restored tab whose panes aren't all tried yet: where focus goes if a pane fails.
struct PendingTab {
    uid: u64,
    /// The reserved id of each leaf of the saved tree, in `leaves` order.
    ids: Vec<PaneId>,
}

/// What a lazy restore still has to do.
#[derive(Default)]
pub(in crate::app) struct Pending {
    /// Panes to open, in the order to open them (the shown tab's first).
    panes: Vec<PendingPane>,
    tabs: Vec<PendingTab>,
    /// Reserved ids whose pane failed to open.
    failed: Vec<PaneId>,
    /// `restore_session` ran this frame: the first frame is drawn before the rest opens.
    fresh: bool,
}

impl Pending {
    pub(in crate::app) fn is_empty(&self) -> bool {
        self.panes.is_empty() && self.tabs.is_empty()
    }
}

/// The saved tab's leaf cards, each sized for its place in the saved layout (a zoomed tab's
/// focused pane fills the area).
fn leaf_cards(t: &TabState, zoomed: bool, area: egui::Rect) -> Vec<egui::Rect> {
    let mut cards = Vec::new();
    shape(&t.root, &mut 0).layout(area, PANE_GAP, &mut cards, &mut Vec::new());
    (0..t.root.leaves().len())
        .map(|i| match cards.iter().find(|(id, _)| *id == i as PaneId) {
            Some(&(_, r)) if !(zoomed && i == t.focused) => r,
            _ => area,
        })
        .collect()
}

/// A wake that does nothing: an autosave's answer waits for the next frame, it doesn't ask for one.
struct NoWake;

impl Wake for NoWake {
    fn wake(&self) {}
}

/// What the window knows about the session file: the session to restore, whether this window
/// keeps the file, and what decides when it's saved. Kept by `App` as `session`.
pub(in crate::app) struct SessionState {
    /// The last session, to bring back on the first frame (see `crate::session`).
    pub(in crate::app) restore_at_start: Option<crate::session::Session>,
    /// This window keeps the session file: a plain launch holding the session lock (not a
    /// second window, `-e`, or another nex already running).
    pub(in crate::app) save_session: bool,
    /// The session lock, held for the window's lifetime (see `session::try_lock`).
    pub(in crate::app) _session_lock: Option<crate::session::Lock>,
    /// A tab was open at some point (a window that never opened one leaves the file alone).
    pub(in crate::app) had_tabs: bool,
    /// The last close was the user's: a close action, or a shell exiting right after the user
    /// typed into it (`exit`, Ctrl+D).
    pub(in crate::app) closed_by_user: bool,
    /// A shell exited without the user (logout's SIGHUP, a killed shell, a program ending):
    /// the session file is left as it was (no autosave, save on exit or clear) until the
    /// user next types, clicks or closes something.
    pub(in crate::app) session_suspended: bool,
    /// When the user last pressed a key, clicked or typed into the window.
    pub(in crate::app) last_user_input: Option<Instant>,
    /// The session as last written, so unchanged polls don't touch the disk.
    pub(in crate::app) saved_session: Option<String>,
    /// Something the session file records may have changed since the last autosave (see
    /// [`App::mark_session_dirty`]): autosave builds no snapshot while this is `false`.
    pub(in crate::app) dirty: bool,
    /// The panes of a lazy restore still to open.
    pub(in crate::app) pending: Pending,
    /// The autosave being written, answering with the JSON it wrote (`None`: unchanged).
    pub(in crate::app) autosave: Job<Option<String>>,
    /// How many snapshots [`App::snapshot_session`] has built, for tests that check work is
    /// skipped while nothing changed.
    #[cfg(test)]
    pub(in crate::app) snapshots: std::cell::Cell<usize>,
}

impl SessionState {
    /// `restore_at_start`, `save_session` and the lock as App::new got them; everything else starts off.
    pub(in crate::app) fn new(
        restore_at_start: Option<crate::session::Session>,
        save_session: bool,
        session_lock: Option<crate::session::Lock>,
    ) -> Self {
        SessionState {
            restore_at_start,
            save_session,
            _session_lock: session_lock,
            had_tabs: false,
            closed_by_user: false,
            session_suspended: false,
            last_user_input: None,
            saved_session: None,
            dirty: true,
            pending: Pending::default(),
            autosave: Job::new(),
            #[cfg(test)]
            snapshots: Default::default(),
        }
    }
}

/// What a snapshot asks of the resume reads: for the leaf numbered `leaf` (every leaf of every
/// tab counts, tabs in order then the Files tab, each tree left to right, a pinned pane each
/// time it appears), the command `argv` of job `pid` rewritten to resume its conversation.
type Resume<'a> = &'a mut dyn FnMut(usize, &[String], u32) -> Option<Vec<String>>;

impl App {
    /// The window as it is now, or `None` once every tab is closed.
    pub(in crate::app) fn snapshot_session(&self) -> Option<Session> {
        self.snapshot_with(&mut |_, argv, pid| crate::agents::local::resume_command(argv, pid))
    }

    /// [`snapshot_session`](Self::snapshot_session) with `resume` doing the resume reads.
    fn snapshot_with(&self, resume: Resume) -> Option<Session> {
        #[cfg(test)]
        self.session.snapshots.set(self.session.snapshots.get() + 1);
        let leaf = &mut 0;
        let tabs: Vec<TabState> = self.tabs.iter().map(|t| self.tab_state(t, leaf, resume)).collect();
        let explorer = self.tabs.home().map(|t| self.tab_state(t, leaf, resume));
        if tabs.is_empty() && explorer.is_none() {
            return None;
        }
        Some(Session { tabs, active: self.tabs.active(), explorer, explorer_active: self.tabs.home_shown() })
    }

    fn tab_state(&self, tab: &Tab, leaf: &mut usize, resume: Resume) -> TabState {
        let focused = tab.root.iter().position(|p| p == tab.focused).unwrap_or(0);
        TabState { root: self.pane_node(&tab.root, leaf, resume), focused, zoomed: tab.zoomed }
    }

    fn pane_node(&self, node: &Node, leaf: &mut usize, resume: Resume) -> PaneNode {
        match node {
            Node::Leaf(id) => {
                let n = *leaf;
                *leaf += 1;
                let sticky = self.sticky.iter().position(|p| p == id).map(|i| i as u32);
                if self.panes.get(*id).is_none()
                    && let Some(p) = self.session.pending.panes.iter().find(|p| p.id == *id)
                {
                    return PaneNode::Leaf(Self::pending_state(&p.state, sticky));
                }
                let note = self.panes.note(*id);
                PaneNode::Leaf(PaneState {
                    kind: self.pane_kind(*id).unwrap_or(PaneKind::Terminal),
                    // A note's folder is its own, on its host when it has one.
                    cwd: note.map(|n| Some(n.dir().to_path_buf())).unwrap_or_else(|| self.pane_cwd(*id)),
                    font_size: self.pane_fonts.get(id).copied(),
                    command: self.panes.terminal(*id).and_then(|t| t.running_command(|argv, pid| resume(n, argv, pid))),
                    sticky,
                    note: note.map(|n| n.file().to_string()),
                    note_host: note.and_then(|n| n.folder().host()).map(|h| h.target.clone()),
                })
            }
            Node::Split { axis, ratio, a, b } => {
                let a = Box::new(self.pane_node(a, leaf, resume));
                PaneNode::Split { axis: *axis, ratio: *ratio, a, b: Box::new(self.pane_node(b, leaf, resume)) }
            }
        }
    }

    /// What the pane saved as `saved` and not opened yet would report once opened.
    fn pending_state(saved: &PaneState, sticky: Option<u32>) -> PaneState {
        let agents = saved.kind == PaneKind::Agents;
        PaneState {
            kind: saved.kind,
            // A note's folder is where its file is: it isn't moved to one that exists.
            cwd: if saved.kind == PaneKind::Note { saved.cwd.clone() } else { (!agents).then(|| restore_dir(saved.cwd.as_ref())) },
            font_size: if agents { None } else { saved.font_size },
            command: if saved.kind == PaneKind::Terminal { saved.command.clone() } else { None },
            sticky,
            note: saved.note.clone(),
            note_host: saved.note_host.clone(),
        }
    }

    /// Rebuild the tabs of `s`, opening the panes of the tab shown now; the others open on
    /// later frames (see [`session_frame`](Self::session_frame)). Every id is reserved here, in
    /// the order a restore of all panes at once would use. Panes that fail to spawn are left out
    /// (their sibling takes their place). Returns `false` if nothing at all could be opened.
    pub(in crate::app) fn restore_session(&mut self, ctx: &egui::Context, s: Session) -> bool {
        let saved = saved_tabs(&s);
        // The pinned panes met so far, by their saved number: every tab lists each one, the
        // first leaf with a number takes an id and the rest share it.
        let mut pins: Vec<(u32, PaneId)> = Vec::new();
        let mut reserved: Vec<(Vec<PaneId>, u64)> = Vec::new();
        for t in &saved {
            let mut ids = Vec::new();
            for p in t.root.leaves() {
                let shared = p.sticky.and_then(|n| pins.iter().find(|(m, _)| *m == n)).map(|&(_, id)| id);
                let id = shared.unwrap_or_else(|| self.alloc_pane_id());
                if let (Some(n), None) = (p.sticky, shared) {
                    pins.push((n, id));
                }
                ids.push(id);
            }
            reserved.push((ids, self.alloc_pane_id()));
        }

        let area = self.frame.content_area;
        let mut built = Vec::new();
        let mut cards = Vec::new();
        let mut pending = Pending { fresh: true, ..Default::default() };
        for (t, (ids, uid)) in saved.iter().zip(&reserved) {
            let zoomed = t.zoomed && ids.len() > 1;
            let open: Vec<Option<PaneId>> = ids.iter().map(|&id| Some(id)).collect();
            let focused = nearest_open(&open, t.focused).unwrap_or_default();
            let mut tab = Tab::new(*uid, focused);
            tab.zoomed = zoomed;
            tab.root = build(&t.root, &open, &mut 0).unwrap_or(Node::Leaf(focused));
            built.push(tab);
            cards.push(leaf_cards(t, zoomed, area));
            pending.tabs.push(PendingTab { uid: *uid, ids: ids.clone() });
        }
        // The panes to open, the shown tab's first; a pinned one opens once, with its first leaf.
        let mut listed = HashSet::new();
        for i in opening_order(&s) {
            for ((p, &id), &card) in saved[i].root.leaves().into_iter().zip(&reserved[i].0).zip(&cards[i]) {
                if listed.insert(id) {
                    pending.panes.push(PendingPane { id, state: p.clone(), card });
                }
            }
        }
        let home = if s.explorer.is_some() { built.pop() } else { None };
        self.tabs = TabSet::restored(built, home, s.active, s.explorer_active);
        pins.sort_by_key(|&(n, _)| n);
        self.sticky = pins.into_iter().map(|(_, id)| id).collect();
        self.session.pending = pending;

        self.open_shown_pending(ctx);
        // The shell started before the window is for the first terminal (`first_shell_dir`):
        // when the shown tab has none, open that one now, so nothing else (a tab the user
        // opens meanwhile) takes it.
        if self.launch.early_terminal.is_some() {
            self.open_pending_panes(ctx, 1, |p| p.state.kind == PaneKind::Terminal);
        }
        // Only an Agents tab came back: there's nothing to watch without a terminal, so start
        // a fresh one beside it.
        if self.tabs.is_empty() && !self.home_keeps_window() {
            self.session.pending = Pending::default();
            return false;
        }
        self.prune_sticky_tabs();
        true
    }

    /// The restore's turn for this frame, run before anything draws: open every pending pane
    /// of the tab being shown (so a tab is never drawn half built), then, once the first frame
    /// has gone by, a few of the other tabs'.
    fn restore_step(&mut self, ctx: &egui::Context) {
        let mut opened = self.open_shown_pending(ctx);
        if !std::mem::take(&mut self.session.pending.fresh) {
            opened += self.open_pending_panes(ctx, RESTORE_PANES_PER_FRAME, |_| true);
        }
        if opened > 0 {
            self.mark_session_dirty();
        }
        if self.session.pending.is_empty() {
            // Every tab that was left failed to open: start fresh, as a first frame would.
            if self.tabs.is_empty() && !self.home_keeps_window() {
                let cwd = std::env::current_dir().ok();
                self.new_tab(ctx, cwd, None);
            }
        } else {
            ctx.request_repaint();
        }
    }

    /// [`open_shown_pending`](Self::open_shown_pending) for the frame loop: after anything that
    /// may have shown another tab (an action), and once more before drawing, so a restored tab
    /// is never drawn, nor sent anything, half built.
    pub(in crate::app) fn open_shown_pending_panes(&mut self, ctx: &egui::Context) {
        if !self.session.pending.panes.is_empty() && self.open_shown_pending(ctx) > 0 {
            self.mark_session_dirty();
        }
    }

    /// Open the home tab's pending panes now: with no terminal tab left, whether the window
    /// stays open depends on them (`home_keeps_window`).
    pub(in crate::app) fn open_home_pending_panes(&mut self, ctx: &egui::Context) {
        if self.session.pending.panes.is_empty() {
            return;
        }
        let home: Vec<PaneId> = self.tabs.home().map(|t| t.root.iter().collect()).unwrap_or_default();
        if self.open_pending_panes(ctx, usize::MAX, |p| home.contains(&p.id)) > 0 {
            self.mark_session_dirty();
        }
    }

    /// Open the pending panes of the tab being shown, all of them. Returns how many it tried.
    fn open_shown_pending(&mut self, ctx: &egui::Context) -> usize {
        let mut tried = 0;
        loop {
            if self.session.pending.panes.is_empty() {
                break;
            }
            let shown: Vec<PaneId> = self.tabs.current().map(|t| t.root.iter().collect()).unwrap_or_default();
            let n = self.open_pending_panes(ctx, usize::MAX, |p| shown.contains(&p.id));
            tried += n;
            // A tab that failed entirely leaves another one shown: that one is next.
            if n == 0 {
                break;
            }
        }
        tried
    }

    /// Try to open up to `limit` pending panes that satisfy `want`, then finish the tabs that
    /// have nothing left. Returns how many it tried.
    fn open_pending_panes(&mut self, ctx: &egui::Context, limit: usize, want: impl Fn(&PendingPane) -> bool) -> usize {
        self.drop_closed_pending();
        let mut take = Vec::new();
        let panes = &mut self.session.pending.panes;
        let mut i = 0;
        while i < panes.len() && take.len() < limit {
            if want(&panes[i]) {
                take.push(panes.remove(i));
            } else {
                i += 1;
            }
        }
        for p in &take {
            if !self.open_pending_pane(ctx, p) {
                self.session.pending.failed.push(p.id);
                // A pinned pane that didn't open isn't pinned.
                self.sticky.retain(|&s| s != p.id);
                self.drop_failed_pane(p.id);
            }
        }
        self.finish_pending_tabs();
        take.len()
    }

    /// Forget what is pending for tabs the user has closed meanwhile.
    fn drop_closed_pending(&mut self) {
        let live: HashSet<u64> = self.tabs.all().map(|t| t.uid).collect();
        let pending = &mut self.session.pending;
        pending.tabs.retain(|t| live.contains(&t.uid));
        let wanted: HashSet<PaneId> = pending.tabs.iter().flat_map(|t| t.ids.iter().copied()).collect();
        pending.panes.retain(|p| wanted.contains(&p.id));
    }

    /// Open pending pane `p` under its reserved id.
    fn open_pending_pane(&mut self, ctx: &egui::Context, p: &PendingPane) -> bool {
        let id = self.restore_pane(ctx, p.id, &p.state, p.card);
        debug_assert!(id.is_none_or(|id| id == p.id), "pane opened as {id:?}, reserved {}", p.id);
        id.is_some()
    }

    /// Pending pane `id` failed to open: it leaves every tree it is in now, as a closed pane
    /// would (its sibling takes its place), so the trees keep whatever changed since the
    /// restore and a snapshot never lists it. Focus on it moves to the nearest pane in the
    /// saved order. A tab left with nothing is closed.
    fn drop_failed_pane(&mut self, id: PaneId) {
        let pending = &self.session.pending;
        let mut empty = Vec::new();
        for tab in self.tabs.all_mut() {
            if !tab.root.contains(id) {
                continue;
            }
            if !tab.root.remove(id) {
                // It was the tab's only pane.
                empty.push(tab.uid);
                continue;
            }
            tab.zoomed &= tab.root.len() > 1;
            if tab.focused == id {
                let root = &tab.root;
                let nearest = pending.tabs.iter().find(|t| t.uid == tab.uid).and_then(|t| {
                    let open: Vec<Option<PaneId>> = t.ids.iter().map(|&i| (!pending.failed.contains(&i) && root.contains(i)).then_some(i)).collect();
                    nearest_open(&open, t.ids.iter().position(|&i| i == id)?)
                });
                tab.focused = nearest.or_else(|| root.iter().next()).unwrap_or(tab.focused);
            }
        }
        for uid in empty {
            if self.tabs.home().is_some_and(|h| h.uid == uid) {
                self.tabs.take_home();
            } else if let Some(i) = self.tabs.index_of_uid(uid) {
                self.tabs.remove(i);
            }
        }
        self.prune_sticky_tabs();
    }

    /// Forget the tabs whose panes have all been tried.
    fn finish_pending_tabs(&mut self) {
        let waiting: HashSet<PaneId> = self.session.pending.panes.iter().map(|p| p.id).collect();
        self.session.pending.tabs.retain(|t| t.ids.iter().any(|id| waiting.contains(id)));
    }

    /// Open pane `p` under `id`.
    fn restore_pane(&mut self, ctx: &egui::Context, id: PaneId, p: &PaneState, card: egui::Rect) -> Option<PaneId> {
        let dir = restore_dir(p.cwd.as_ref());
        match p.kind {
            PaneKind::Terminal => {
                let id = self.spawn_pane_as(ctx, id, Some(dir), None, card, p.font_size)?;
                if let (Some(cmd), Some(t)) = (&p.command, self.panes.terminal_mut(id)) {
                    t.queue_command(cmd);
                }
                Some(id)
            }
            PaneKind::Explorer => {
                let pane = Pane::Explorer(self.explorer_at(ctx, Location::local(dir)));
                self.add_pane_as(id, pane, p.font_size);
                Some(id)
            }
            PaneKind::Diff => {
                self.add_pane_as(id, Pane::Diff(crate::git_diff::GitDiff::new(ctx, dir)), p.font_size);
                Some(id)
            }
            PaneKind::Agents => {
                self.add_pane_as(id, Pane::Agents(crate::agents::AgentsPane::new()), None);
                Some(id)
            }
            PaneKind::Note => {
                // Its leaf holds the note's file; without one there is nothing to open.
                let file = p.note.clone()?;
                let dir = p.cwd.clone()?;
                let folder = match p.note_host.clone() {
                    Some(target) => {
                        let direct = self.ssh.remote_hosts.direct_host(&target);
                        crate::project_notes::Folder::remote(crate::project_notes::store::Host { target, direct }, dir)
                    }
                    None => crate::project_notes::Folder::local(dir),
                };
                // Its own zoom comes back with it, as a Changes pane's does.
                self.add_pane_as(id, Pane::Note(crate::project_notes::pane::NotePane::open(ctx, folder, file)), p.font_size);
                Some(id)
            }
        }
    }

    /// Whether this window keeps the session file: it holds the lock, `restore-session` is
    /// on (off, the file is neither written nor removed), and no burst of shell exits has
    /// suspended it.
    pub(in crate::app) fn keeps_session(&self) -> bool {
        self.session.save_session && self.cfg.restore_session && !self.session.session_suspended
    }

    /// Whether the window emptying now means the next launch should start fresh: the user
    /// closed the last tab (not a logout killing the shells, nor a first frame that never
    /// opened a tab).
    pub(in crate::app) fn forgets_session_when_empty(&self) -> bool {
        self.keeps_session() && self.session.had_tabs && self.session.closed_by_user
    }

    /// Whether pane `id`'s shell exiting was the user's doing: they typed into it (and into
    /// the window) in the last few seconds, as with `exit` or Ctrl+D.
    pub(in crate::app) fn exit_by_user(&self, id: PaneId) -> bool {
        let recent = |at: Instant| at.elapsed() < USER_EXIT_WINDOW;
        self.session.last_user_input.is_some_and(recent) && self.panes.terminal(id).is_some_and(|t| recent(t.last_input))
    }

    /// The user closed a pane or tab (a close action or button): the session follows again.
    pub(in crate::app) fn user_closing(&mut self) {
        self.session.closed_by_user = true;
        self.session.session_suspended = false;
    }

    /// Something the session file records may have changed (a tab, a split, a pane's folder,
    /// zoom or running program): the next autosave builds a snapshot and compares it.
    pub(in crate::app) fn mark_session_dirty(&mut self) {
        self.session.dirty = true;
    }

    /// The session's work for one frame, run by `update` every frame before drawing: build
    /// more of the panes `restore_session` left for later, and take a finished autosave's
    /// answer.
    pub(in crate::app) fn session_frame(&mut self, ctx: &egui::Context) {
        if let Some(Some(json)) = self.session.autosave.poll() {
            self.session.saved_session = Some(json);
        }
        if !self.session.pending.is_empty() {
            self.restore_step(ctx);
        }
    }

    /// Write the session if it changed since the last write (called every process poll). The
    /// UI thread takes the snapshot; reading the agents' resume ids, the JSON and the write
    /// happen on a thread, whose answer `session_frame` picks up.
    pub(in crate::app) fn autosave_session(&mut self) {
        self.autosave_with(session::save_json);
    }

    /// [`autosave_session`](Self::autosave_session) writing with `write` (given the ticket
    /// taken for this snapshot).
    pub(in crate::app) fn autosave_with(&mut self, write: impl FnOnce(u64, &str) -> std::io::Result<bool> + Send + 'static) {
        if !self.keeps_session() || !std::mem::take(&mut self.session.dirty) {
            return;
        }
        if self.session.autosave.running() {
            // One at a time: the one being written was compared with the last write, and a
            // second, started now, would compare with that same stale write. This change waits
            // for the next poll.
            self.session.dirty = true;
            return;
        }
        let mut reads = Vec::new();
        let Some(s) = self.snapshot_with(&mut |leaf, argv, pid| {
            reads.push(ResumeRead { leaf, argv: argv.to_vec(), pid });
            None
        }) else {
            return;
        };
        // Taken here, so the file ends with the newest snapshot whichever write is last to run.
        let ticket = session::write_ticket();
        let last = self.session.saved_session.clone();
        let work = move || write_autosave(s, &reads, crate::agents::local::resume_command, last.as_deref(), |json| write(ticket, json));
        if !self.session.autosave.start("nex-autosave", NoWake, work) {
            self.session.dirty = true;
        }
    }

    /// Quitting with tabs open: save them. (A window that emptied already decided in
    /// `close_if_empty` whether to forget the session.)
    pub(in crate::app) fn save_session_on_exit(&mut self) {
        if !self.keeps_session() {
            return;
        }
        // Whatever an autosave still has to say is older than this.
        self.session.autosave.cancel();
        // Catch a program started since the last poll.
        for (_, t) in self.panes.terminals_mut() {
            t.refresh_process_info();
        }
        if let Some(s) = self.snapshot_session()
            && let Err(e) = session::save(&s)
        {
            eprintln!("nex: session: {e}");
        }
    }

    /// The user closed the last tab: the next launch starts fresh.
    pub(in crate::app) fn forget_session(&mut self) {
        self.session.autosave.cancel();
        session::clear();
        self.session.saved_session = None;
    }
}

/// A resume read the UI thread leaves to the autosave thread: leaf `leaf` runs `argv` as job `pid`.
struct ResumeRead {
    leaf: usize,
    argv: Vec<String>,
    pid: u32,
}

/// Every leaf of `s`, in the order snapshots number them.
fn leaves_mut(s: &mut Session) -> Vec<&mut PaneState> {
    fn walk<'a>(node: &'a mut PaneNode, out: &mut Vec<&'a mut PaneState>) {
        match node {
            PaneNode::Leaf(p) => out.push(p),
            PaneNode::Split { a, b, .. } => {
                walk(a, out);
                walk(b, out);
            }
        }
    }
    let mut out = Vec::new();
    for t in s.tabs.iter_mut().chain(s.explorer.as_mut()) {
        walk(&mut t.root, &mut out);
    }
    out
}

/// The autosave's work, run on its own thread: put each of `reads`' resume commands (from
/// `resume`) into the snapshot `s`, serialize it once, and `write` it unless it equals `last`.
/// Returns the JSON when it differed, also if the write failed (reported here), so a broken
/// disk isn't retried every poll.
fn write_autosave(
    mut s: Session,
    reads: &[ResumeRead],
    resume: impl Fn(&[String], u32) -> Option<Vec<String>>,
    last: Option<&str>,
    write: impl FnOnce(&str) -> std::io::Result<bool>,
) -> Option<String> {
    let mut leaves = leaves_mut(&mut s);
    for r in reads {
        if let (Some(cmd), Some(leaf)) = (resume(&r.argv, r.pid), leaves.get_mut(r.leaf)) {
            leaf.command = Some(cmd);
        }
    }
    let json = s.to_json();
    if last == Some(json.as_str()) {
        return None;
    }
    if let Err(e) = write(&json) {
        eprintln!("nex: session: {e}");
    }
    Some(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_falls_back_to_the_nearest_open_pane() {
        assert_eq!(nearest_open(&[Some(1), Some(2), Some(3)], 1), Some(2));
        assert_eq!(nearest_open(&[None, Some(2), None, Some(4)], 2), Some(2));
        assert_eq!(nearest_open(&[Some(1), None, None, Some(4)], 2), Some(4));
        assert_eq!(nearest_open(&[Some(1), None, Some(3)], 1), Some(1));
        assert_eq!(nearest_open(&[None, None], 0), None);
    }

    #[test]
    fn a_failed_leaf_hands_its_split_to_its_sibling() {
        use crate::pane::Axis;
        let leaf = || {
            PaneNode::Leaf(PaneState {
                kind: PaneKind::Explorer,
                cwd: None,
                font_size: None,
                command: None,
                sticky: None,
                note: None,
                note_host: None,
            })
        };
        let split = |a, b| PaneNode::Split { axis: Axis::Horizontal, ratio: 0.3, a: Box::new(a), b: Box::new(b) };
        let tree = split(leaf(), split(leaf(), leaf()));
        assert_eq!(build(&tree, &[Some(7), None, Some(9)], &mut 0).unwrap().panes(), vec![7, 9]);
        assert!(build(&tree, &[None, None, None], &mut 0).is_none());
        assert_eq!(shape(&tree, &mut 0).panes(), vec![0, 1, 2]);
    }

    fn terminal(argv: &[&str]) -> PaneNode {
        let command = (!argv.is_empty()).then(|| argv.iter().map(|a| a.to_string()).collect());
        PaneNode::Leaf(PaneState { kind: PaneKind::Terminal, cwd: None, font_size: None, command, sticky: None, note: None, note_host: None })
    }

    fn two_shells_and_files(argv: &[&str]) -> Session {
        use crate::pane::Axis;
        let split = TabState {
            root: PaneNode::Split { axis: Axis::Horizontal, ratio: 0.5, a: Box::new(terminal(argv)), b: Box::new(terminal(argv)) },
            focused: 0,
            zoomed: false,
        };
        Session { tabs: vec![split], active: 0, explorer: Some(TabState { root: terminal(&[]), focused: 0, zoomed: false }), explorer_active: false }
    }

    fn commands(json: &str) -> Vec<Option<Vec<String>>> {
        let mut s = Session::from_json(json).unwrap();
        leaves_mut(&mut s).into_iter().map(|p| p.command.clone()).collect()
    }

    #[test]
    fn autosave_puts_each_leafs_own_resume_command_in() {
        let s = two_shells_and_files(&["claude"]);
        // Both leaves ran `claude`; the third leaf (the Files tab's) read nothing.
        let reads = [ResumeRead { leaf: 0, argv: vec!["claude".into()], pid: 10 }, ResumeRead { leaf: 1, argv: vec!["claude".into()], pid: 11 }];
        let resume = |argv: &[String], pid: u32| Some(vec![argv[0].clone(), "--resume".into(), format!("id-{pid}")]);
        let written = std::cell::RefCell::new(Vec::new());
        let json = write_autosave(s, &reads, resume, None, |j| {
            written.borrow_mut().push(j.to_string());
            Ok(true)
        })
        .unwrap();
        assert_eq!(written.into_inner(), vec![json.clone()]);
        let cmd = |pid: u32| Some(vec!["claude".to_string(), "--resume".into(), format!("id-{pid}")]);
        assert_eq!(commands(&json), vec![cmd(10), cmd(11), None]);
    }

    #[test]
    fn autosave_writes_only_what_changed() {
        let write_count = std::cell::Cell::new(0);
        let write = |_: &str| {
            write_count.set(write_count.get() + 1);
            Ok(true)
        };
        let none = |_: &[String], _: u32| None;
        let first = write_autosave(two_shells_and_files(&["sleep", "30"]), &[], none, None, write).unwrap();
        assert_eq!(write_count.get(), 1);
        // The same session again: nothing written, nothing to remember.
        assert_eq!(write_autosave(two_shells_and_files(&["sleep", "30"]), &[], none, Some(&first), write), None);
        assert_eq!(write_count.get(), 1);
        // A changed one is written.
        let second = write_autosave(two_shells_and_files(&["sleep", "60"]), &[], none, Some(&first), write).unwrap();
        assert_ne!(second, first);
        assert_eq!(write_count.get(), 2);
        // A write that fails is still remembered, so it isn't retried every poll.
        let failing = |_: &str| Err(std::io::Error::other("disk full"));
        assert!(write_autosave(two_shells_and_files(&["top"]), &[], none, Some(&second), failing).is_some());
    }

    #[test]
    fn restore_opens_the_shown_tab_first() {
        use crate::pane::Axis;
        let tab = |cwd: &str| TabState {
            root: PaneNode::Split {
                axis: Axis::Horizontal,
                ratio: 0.5,
                a: Box::new(PaneNode::Leaf(PaneState {
                    kind: PaneKind::Explorer,
                    cwd: None,
                    font_size: None,
                    command: None,
                    sticky: None,
                    note: None,
                    note_host: None,
                })),
                b: Box::new(PaneNode::Leaf(PaneState {
                    kind: PaneKind::Terminal,
                    cwd: Some(cwd.into()),
                    font_size: None,
                    command: None,
                    sticky: None,
                    note: None,
                    note_host: None,
                })),
            },
            focused: 0,
            zoomed: false,
        };
        let s = Session { tabs: vec![tab("/"), tab("/usr")], active: 1, explorer: Some(tab("/tmp")), explorer_active: false };
        assert_eq!(opening_order(&s), vec![1, 0, 2]);
        assert_eq!(first_shell_dir(&s), Some(PathBuf::from("/usr")));
        let s = Session { explorer_active: true, ..s };
        assert_eq!(opening_order(&s), vec![2, 0, 1]);
        assert_eq!(first_shell_dir(&s), Some(PathBuf::from("/tmp")));
    }
}
