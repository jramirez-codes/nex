//! Sticky (pinned) panes: panes that follow the user from tab to tab (Shift + the header's ×
//! turns it into a pin; Ctrl+Shift+P pins the focused pane). Any number can be pinned, and
//! each is pinned or unpinned on its own. Each is a leaf in every tab's split tree, the Files
//! tab's too, along the same side and as thick in all of them: the window keeps one list of
//! places (`pins/`), and whatever changes it lays every tab out around it again
//! ([`App::set_pins`]). A tab may have panes of its own share a pinned one's length.

use crate::pane::{Direction, PaneId};

use crate::app::App;
use crate::app::workspace::panes::pins::{Pins, Room};
use crate::app::workspace::tabs::tab::Tab;

/// Where a newly sticky pane goes in a tab when there's nothing better to go on (it filled
/// its tab): a column on the right, beside the tab's panes.
const DEFAULT_PLACE: (Direction, f32) = (Direction::Right, 0.4);
/// The same on mobile (Android, iOS, or `tab-bar = sidebar`): a band along the top, above
/// the tab's panes, since a phone's screen is too narrow for two columns.
const MOBILE_PLACE: (Direction, f32) = (Direction::Up, 0.4);

impl App {
    pub(in crate::app) fn is_sticky(&self, id: PaneId) -> bool {
        self.sticky.contains(id)
    }

    /// Whether every pane of `tab` is pinned (it only holds panes every other tab has).
    fn only_pinned(&self, tab: &Tab) -> bool {
        tab.root.iter().all(|p| self.is_sticky(p))
    }

    /// Make `pins` the window's pinned panes, and lay every tab out around them, but for the
    /// tab with uid `laid`, which is already.
    pub(in crate::app) fn set_pins(&mut self, pins: Pins, laid: Option<u64>) {
        let old = std::mem::replace(&mut self.sticky, pins);
        for t in self.tabs.all_mut().filter(|t| Some(t.uid) != laid) {
            self.sticky.relay(&old, &mut t.root);
        }
    }

    /// Pane `id` isn't a pinned one any more, but still in every tab's tree.
    pub(in crate::app) fn forget_pin(&mut self, id: PaneId) {
        let mut pins = self.sticky.clone();
        pins.remove(id);
        self.set_pins(pins, None);
    }

    /// What pinned panes' places are worked out against.
    pub(in crate::app) fn pin_room(&self) -> Room {
        Room { area: self.frame.content_area, stacks: self.sticky_stacks() }
    }

    /// Give the split at `path` of the shown tab `ratio`: in every tab, if it is a pinned
    /// pane's.
    pub(in crate::app) fn set_split_ratio(&mut self, path: &[bool], ratio: f32) {
        let mut pins = self.sticky.clone();
        if self.cur_tab().is_some_and(|t| pins.set_ratio(&t.root, path, ratio)) {
            self.set_pins(pins, None);
        } else if let Some(r) = self.cur_tab_mut().and_then(|t| t.root.ratio_mut(path)) {
            *r = ratio;
        }
    }

    /// Pin pane `id` (of the shown tab) so it follows the user to every tab, or unpin it.
    /// The other pinned panes stay pinned, and where they are.
    pub(in crate::app) fn toggle_sticky(&mut self, ctx: &egui::Context, id: PaneId) {
        if self.is_sticky(id) {
            self.unstick(id);
            ctx.request_repaint();
            return;
        }
        let (room, default) = (self.pin_room(), self.default_place());
        let Some(tab) = self.tabs.current_mut().filter(|t| t.contains(id)) else { return };
        let mut pins = self.sticky.clone();
        pins.pin(&tab.root, id, room, default);
        // It moves to a whole side if it wasn't along one.
        tab.motion.kick_reflow(ctx);
        self.set_pins(pins, None);
        ctx.request_repaint();
    }

    /// Mobile stacks a sticky pane under the others rather than beside them, unless where
    /// it already sits says otherwise.
    fn sticky_stacks(&self) -> bool {
        crate::platform::SOFT_KEYBOARD || self.cfg.sidebar()
    }

    /// Where a sticky pane goes when nothing says where.
    pub(in crate::app) fn default_place(&self) -> (Direction, f32) {
        if self.sticky_stacks() { MOBILE_PLACE } else { DEFAULT_PLACE }
    }

    /// `tab` (just made) with the pinned panes in their places.
    pub(in crate::app) fn with_sticky(&self, mut tab: Tab) -> Tab {
        self.sticky.lay(&mut tab.root);
        tab
    }

    /// Pane `id` stops being sticky: it stays in the shown tab only (or, if that one doesn't
    /// have it, the first that does). Other pinned panes stay pinned.
    pub(in crate::app) fn unstick(&mut self, id: PaneId) {
        if !self.is_sticky(id) {
            return;
        }
        self.forget_pin(id);
        let keep = self.cur_tab().filter(|t| t.contains(id)).or_else(|| self.tabs.all().find(|t| t.contains(id))).map(|t| t.uid);
        let mut lone = Vec::new();
        for t in self.tabs.all_mut().filter(|t| Some(t.uid) != keep) {
            if !t.drop_leaf(id) {
                lone.push(t.uid);
            }
        }
        // Tabs that had only it (there shouldn't be any: see `prune_sticky_tabs`).
        self.drop_tabs(&lone);
    }

    /// No tab holds only pinned panes: such a tab (its last other pane closed or moved away)
    /// closes, and the pinned panes live on in the others. If every tab is down to them, they
    /// stop being sticky and are the panes of the tab being shown.
    pub(in crate::app) fn prune_sticky_tabs(&mut self) {
        if self.sticky.is_empty() {
            return;
        }
        let lone: Vec<u64> = self.tabs.all().filter(|t| self.only_pinned(t)).map(|t| t.uid).collect();
        if lone.is_empty() {
            return;
        }
        let total = self.tabs.len() + usize::from(self.tabs.home().is_some());
        if lone.len() < total {
            self.drop_tabs(&lone);
            return;
        }
        let keep = self.cur_tab().map(|t| t.uid);
        self.sticky.clear();
        self.drop_tabs(&lone.into_iter().filter(|&u| Some(u) != keep).collect::<Vec<_>>());
    }

    /// Take the tabs with these uids out of the window, keeping their panes alive.
    pub(in crate::app) fn drop_tabs(&mut self, uids: &[u64]) {
        if self.tabs.home().is_some_and(|t| uids.contains(&t.uid)) {
            self.tabs.take_home();
        }
        while let Some(i) = self.tabs.iter().position(|t| uids.contains(&t.uid)) {
            self.take_tab(i);
        }
    }

    /// Close the sticky pane `id`: it leaves every tab (collapsing out of the shown one).
    /// Other pinned panes stay.
    pub(in crate::app) fn close_sticky(&mut self, ctx: &egui::Context, id: PaneId) {
        let (title, process) = self.pane_label_owned(id);
        let shapes = self.panes.terminal_mut(id).map(|t| t.take_shapes()).unwrap_or_default();
        self.forget_pane(id);
        self.forget_pin(id);
        let shown = self.cur_tab().map(|t| t.uid);
        let mut lone = Vec::new();
        let mut shapes = Some(shapes);
        for t in self.tabs.all_mut() {
            if Some(t.uid) == shown {
                if t.remove_pane(id) {
                    let shapes = shapes.take().unwrap_or_default();
                    t.motion.kick_close(ctx, id, title.clone(), process.clone(), shapes);
                } else {
                    lone.push(t.uid);
                }
            } else if !t.drop_leaf(id) {
                lone.push(t.uid);
            }
        }
        self.drop_tabs(&lone);
        self.prune_sticky_tabs();
    }

    /// After closing tab panes: the pinned panes outlive a tab, unless no tab is left.
    pub(in crate::app) fn forget_sticky_if_alone(&mut self) {
        if self.tabs.is_empty() && self.tabs.home().is_none() {
            for id in std::mem::take(&mut self.sticky).ids() {
                self.forget_pane(id);
            }
        }
    }
}

impl Tab {
    /// Take `pane` out of this (not shown) tab without disturbing the rest: focus moves off
    /// it, and the tab stays zoomed unless it was the zoomed pane. `false` if it was the
    /// only pane.
    pub(in crate::app) fn drop_leaf(&mut self, pane: PaneId) -> bool {
        if !self.root.remove(pane) {
            return false;
        }
        if self.focused == pane {
            self.focused = self.root.iter().next().unwrap_or(self.focused);
            self.zoomed = false;
        }
        self.zoomed &= self.root.len() > 1;
        true
    }
}
