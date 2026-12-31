//! Opening a saved session's panes: the shown tab's before the first frame, the rest over
//! later frames or the moment their tab is shown.

use std::collections::HashSet;

use crate::app::App;
use crate::app::restore::saved::{build, leaf_cards, nearest_open, opening_order, restore_dir, saved_tabs};
use crate::app::restore::{Pending, PendingPane, PendingTab};
use crate::app::workspace::Location;
use crate::app::workspace::layout::Node;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::panes::pins::Pins;
use crate::app::workspace::tabs::tab::Tab;
use crate::app::workspace::tabs::tab_set::TabSet;
use crate::pane::{Direction, PaneId, PaneKind};
use crate::session::{PaneState, Session};

/// A pinned pane of a saved session: its number, the id it takes and its saved place.
type SavedPin = (u32, PaneId, Option<(Direction, f32)>);

/// How many of the other tabs' panes open on a frame.
const RESTORE_PANES_PER_FRAME: usize = 2;

impl App {
    /// Rebuild the tabs of `s`, opening the panes of the tab shown now; the others open on
    /// later frames (see [`session_frame`](Self::session_frame)). Every id is reserved here, in
    /// the order a restore of all panes at once would use. Panes that fail to spawn are left out
    /// (their sibling takes their place). Returns `false` if nothing at all could be opened.
    pub(in crate::app) fn restore_session(&mut self, ctx: &egui::Context, s: Session) -> bool {
        let saved = saved_tabs(&s);
        // The pinned panes met so far, by their saved number: every tab lists each one, the
        // first leaf with a number takes an id and the rest share it.
        let mut pins: Vec<SavedPin> = Vec::new();
        let mut reserved: Vec<(Vec<PaneId>, u64)> = Vec::new();
        for t in &saved {
            let mut ids = Vec::new();
            for p in t.root.leaves() {
                let shared = p.sticky.and_then(|n| pins.iter_mut().find(|(m, ..)| *m == n)).map(|(_, id, place)| {
                    *place = place.or(p.place);
                    *id
                });
                let id = shared.unwrap_or_else(|| self.alloc_pane_id());
                if let (Some(n), None) = (p.sticky, shared) {
                    pins.push((n, id, p.place));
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
        pins.sort_by_key(|&(n, ..)| n);
        let placed: Option<Vec<_>> = pins.iter().map(|&(_, id, place)| place.map(|(side, share)| (id, side, share))).collect();
        let pins = match placed {
            Some(places) => Pins::placed(places),
            None => {
                let ids: Vec<PaneId> = pins.iter().map(|&(_, id, _)| id).collect();
                // Where the tabs disagree on a pinned pane's place, the one shown wins.
                let trees = self.tabs.current().into_iter().chain(self.tabs.all()).map(|t| &t.root);
                let pins = Pins::read(trees, &ids, self.pin_room(), self.default_place());
                self.tabs.all_mut().for_each(|t| pins.unfill(&mut t.root));
                pins
            }
        };
        self.sticky = pins.clone();
        self.set_pins(pins, None);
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
    pub(super) fn restore_step(&mut self, ctx: &egui::Context) {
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
                self.forget_pin(p.id);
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
}
