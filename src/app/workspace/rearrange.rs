//! Moving panes between slots and tabs, and putting a dragged pane back.

use crate::app::workspace::layout::Node;
use crate::app::workspace::tabs::tab::Tab;
use crate::app::{App, PANE_GAP};
use crate::pane::{Direction, PaneId};

impl App {
    /// Swap panes `a` and `b` (in the shown tab). Focus stays on whichever was focused, now
    /// in its new slot; both cards glide there. A pinned pane can't trade slots with one that
    /// isn't, unless that one shares its band: it goes to side `pin_to`, else to the one
    /// nearest the other pane.
    pub(in crate::app) fn swap_panes(&mut self, ctx: &egui::Context, a: PaneId, b: PaneId, pin_to: Option<Direction>) {
        let (room, mut pins) = (self.pin_room(), self.sticky.clone());
        let Some(tab) = self.tabs.current_mut() else { return };
        if tab.zoomed || !pins.swap(&mut tab.root, a, b, pin_to, room) {
            return;
        }
        tab.motion.kick_reflow(ctx);
        let uid = tab.uid;
        self.set_pins(pins, Some(uid));
    }

    /// Move `pane` to the `dir` side of `target`, focusing it. From another tab, that tab
    /// loses it (closing if it was its last pane) and `target`'s tab is shown. A pinned pane
    /// goes along a whole side, in every tab.
    pub(in crate::app) fn move_pane(&mut self, ctx: &egui::Context, pane: PaneId, target: PaneId, dir: Direction) {
        let (room, mut pins) = (self.pin_room(), self.sticky.clone());
        // A pinned target is in every tab: the one meant is the one shown.
        let elsewhere = pins.contains(target) && self.cur_tab().is_some_and(|t| !t.contains(pane));
        if !elsewhere && let Some(tab) = self.tab_with(pane).filter(|t| t.contains(target)) {
            if !tab.zoomed && pins.move_beside(&mut tab.root, pane, target, dir, room) {
                tab.focused = pane;
                tab.motion.kick_reflow(ctx);
                let uid = tab.uid;
                self.set_pins(pins, Some(uid));
            }
            return;
        }
        // The sticky pane is in every tab already.
        if self.is_sticky(pane) {
            return;
        }
        let dst = self.tabs.shown_tab().filter(|&i| self.tabs[i].contains(target)).or_else(|| self.tab_index_with(target));
        let (Some(src), Some(dst)) = (self.tab_index_with(pane), dst) else { return };
        let (src, dst) = (self.tabs[src].uid, self.tabs[dst].uid);
        self.transfer(ctx, pane, src, dst, |root| pins.place_beside(root, target, dir, pane, room));
    }

    /// Move `pane` into the tab with `uid`, beside its focused pane: to the right of a wide
    /// pane, below a tall one. It never shares a pinned pane's band for that: it goes next to it.
    pub(in crate::app) fn pane_to_tab(&mut self, ctx: &egui::Context, pane: PaneId, uid: u64) {
        let (Some(src), Some(dst)) = (self.tab_index_with(pane), self.tabs.index_of_uid(uid)) else { return };
        if src == dst || self.is_sticky(pane) {
            return;
        }
        let tab = &self.tabs[dst];
        let target = tab.focused;
        let mut rects = Vec::new();
        tab.root.layout(self.frame.content_area, PANE_GAP, &mut rects, &mut Vec::new());
        let tall = rects.iter().find(|(id, _)| *id == target).is_some_and(|(_, r)| r.height() > r.width());
        let dir = if tall { Direction::Down } else { Direction::Right };
        let (room, pins) = (self.pin_room(), self.sticky.clone());
        let (target, dir) = pins.outside_beside(&self.tabs[dst].root, target, dir, room);
        let src = self.tabs[src].uid;
        self.transfer(ctx, pane, src, uid, |root| pins.place_beside(root, target, dir, pane, room));
    }

    /// Give `pane` a tab of its own, just after the one it leaves (which keeps its others).
    pub(in crate::app) fn pane_to_new_tab(&mut self, ctx: &egui::Context, pane: PaneId) {
        if self.is_sticky(pane) {
            return;
        }
        let Some(src) = self.tab_index_with(pane) else { return };
        let tab = &mut self.tabs[src];
        if !tab.remove_pane(pane) {
            return;
        }
        tab.motion.kick_reflow(ctx);
        // A fresh uid: the old tab's uid may be this pane's id.
        let uid = self.alloc_pane_id();
        let tab = self.with_sticky(Tab::new(uid, pane));
        self.tabs.insert(src + 1, tab);
        self.show_tab(src + 1);
        self.prune_sticky_tabs();
    }

    /// Move `pane` from the tab with uid `src` into the one with uid `dst` (the home tab can be
    /// either), where `place` puts it in the split tree. It is focused there and that tab is
    /// shown; `src` closes if it was its last pane (the pane lives on).
    pub(super) fn transfer(&mut self, ctx: &egui::Context, pane: PaneId, src: u64, dst: u64, place: impl FnOnce(&mut Node) -> bool) {
        if src == dst {
            return;
        }
        let Some(to) = self.tabs.all_mut().find(|t| t.uid == dst) else { return };
        if !place(&mut to.root) {
            return;
        }
        to.focused = pane;
        to.zoomed = false;
        to.motion.kick_reflow(ctx);
        let Some(from) = self.tabs.all_mut().find(|t| t.uid == src) else { return };
        let stays = from.remove_pane(pane);
        if stays {
            from.motion.kick_reflow(ctx);
        } else {
            self.drop_tabs(&[src]);
        }
        self.show_tab_uid(dst);
        self.prune_sticky_tabs();
    }

    /// Put a pane being dragged by its header back where it was, showing its tab again if
    /// the drag had opened another.
    pub(in crate::app) fn cancel_pane_drag(&mut self, ctx: &egui::Context) {
        let Some(d) = self.input.pane_drag.take() else { return };
        if let Some(tab) = self.cur_tab_mut() {
            tab.motion.kick_reflow(ctx);
        }
        self.show_tab_uid(d.home);
    }
}
