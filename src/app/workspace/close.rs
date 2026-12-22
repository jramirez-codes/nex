//! Closing panes and tabs (the Files tab included), and the ghosts their close animations
//! leave behind.

use crate::app::App;
use crate::app::animation::tab_close::{TabDrawn, TabGhost};
use crate::app::workspace::tabs::tab::Tab;
use crate::pane::PaneId;
use crate::ui::icons;

impl App {
    /// Forget every pane of `tab` (already out of the strip) except the pinned ones, which
    /// live on in the other tabs.
    fn forget_tab_panes(&mut self, tab: &Tab) {
        let panes: Vec<PaneId> = tab.root.panes().into_iter().filter(|&id| !self.is_sticky(id)).collect();
        for id in panes {
            self.forget_pane(id);
        }
    }

    pub(in crate::app) fn close_explorer(&mut self) {
        if let Some(tab) = self.tabs.take_home() {
            self.forget_tab_panes(&tab);
        }
        self.forget_sticky_if_alone();
    }

    /// Close one pane; closing a tab's last pane closes the tab. A pane closed out of a
    /// split collapses and fades out (its last frame is kept for that).
    pub(in crate::app) fn close_pane(&mut self, ctx: &egui::Context, id: PaneId) {
        if self.is_sticky(id) {
            self.close_sticky(ctx, id);
            return;
        }
        self.close_unpinned(ctx, id);
        self.prune_sticky_tabs();
    }

    fn close_unpinned(&mut self, ctx: &egui::Context, id: PaneId) {
        if let Some(n) = self.detach_notice(id) {
            self.chrome.notice = Some(n);
        }
        let (title, process) = self.pane_label_owned(id);
        let shapes = self.panes.terminal_mut(id).map(|t| t.take_shapes()).unwrap_or_default();
        self.forget_pane(id);
        if let Some(tab) = self.tabs.home_mut().filter(|t| t.contains(id)) {
            if tab.remove_pane(id) {
                tab.motion.kick_close(ctx, id, title, process, shapes);
            } else {
                self.close_explorer();
            }
            return;
        }
        let Some(ti) = self.tabs.iter().position(|t| t.contains(id)) else { return };
        let tab = &mut self.tabs[ti];
        if tab.remove_pane(id) {
            tab.motion.kick_close(ctx, id, title, process, shapes);
        } else {
            // The pane is already forgotten: hand its label to the tab's close animation.
            self.close_tab_labeled(ti, Some((title, process)));
        }
    }

    pub(in crate::app) fn close_tab(&mut self, index: usize) {
        self.close_tab_labeled(index, None);
    }

    /// Close tab `index`, leaving a ghost that folds into its × (if it was on screen).
    /// `label` is its `(title, process)` when its pane is already gone.
    fn close_tab_labeled(&mut self, index: usize, label: Option<(String, String)>) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(n) = self.tabs[index].root.iter().find_map(|id| self.detach_notice(id)) {
            self.chrome.notice = Some(n);
        }
        // Read first: taking the last terminal tab out shows the home tab.
        let home_shown = self.tabs.home_shown();
        let Some(tab) = self.take_tab(index) else { return };
        if let Some(&drawn) = self.chrome.strip.tab_rects.get(&tab.uid) {
            for g in self.chrome.strip.tab_ghosts.iter_mut().filter(|g| g.index > index) {
                g.index -= 1;
            }
            let (title, mut process) = label.unwrap_or_else(|| self.pane_label_owned(self.tab_header_pane(&tab)));
            let (mark, title) = icons::title_mark(&process, &title);
            let (mut mark, title) = (mark.map(str::to_string), title.to_string());
            // A tab showing a pipeline closes with the pipeline's tile it had (at rest).
            if self.pane_pipeline(self.tab_header_pane(&tab)).is_some() {
                (process, mark) = (icons::PIPELINE_PROCESS.to_string(), None);
            }
            let drawn = TabDrawn { active: drawn.active && !home_shown, ..drawn };
            self.chrome.strip.tab_ghosts.push(TabGhost { drawn, index, start: None, title, process, mark });
        }
        self.forget_tab_panes(&tab);
        self.forget_sticky_if_alone();
    }

    /// Take tab `index` out of the strip, keeping its panes alive (the caller closes or
    /// rehomes them).
    pub(super) fn take_tab(&mut self, index: usize) -> Option<Tab> {
        self.tabs.remove(index)
    }
}
