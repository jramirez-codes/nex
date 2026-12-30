//! Opening tabs and splitting panes: terminals, the Files tab and Files panes, and Changes
//! panes.

use std::path::{Path, PathBuf};

use egui::{Pos2, Rect};

use crate::app::ssh::follow::Place;
use crate::app::workspace::Location;
use crate::app::workspace::layout::Node;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;
use crate::app::{App, PANE_GAP};
use crate::file_explorer::FileExplorer;
use crate::git_diff::GitDiff;
use crate::pane::{Axis, PaneId};
use crate::remote::machine::Machine;

impl App {
    pub(in crate::app) fn new_tab(&mut self, ctx: &egui::Context, cwd: Option<PathBuf>, command: Option<Vec<String>>) {
        if let Some(id) = self.spawn_pane(ctx, cwd, command, self.frame.content_area, None) {
            let tab = self.with_sticky(Tab::new(id, id));
            let i = self.tabs.push(tab);
            self.show_tab(i);
        }
    }

    /// Show the Files tab (opening it at the focused directory the first time), or hide it
    /// again, back to the terminal tab that was showing.
    pub(in crate::app) fn toggle_explorer(&mut self, ctx: &egui::Context) {
        if self.tabs.home_shown() {
            self.tabs.leave_home();
            return;
        }
        if self.tabs.home().is_none() {
            let at = match self.focused_pane() {
                Some(focused) => self.pane_location_or_home(focused),
                None => Location::local(crate::platform::home_dir().unwrap_or_else(|| PathBuf::from("/"))),
            };
            let b = self.explorer_at(ctx, at);
            let id = self.add_pane(Pane::Explorer(b), None);
            let tab = self.with_sticky(Tab::new(id, id));
            self.tabs.set_home(tab);
        }
        self.tabs.show_home();
    }

    /// Select `item` in the Files tab (opened at `item`'s folder by `--select`).
    pub(in crate::app) fn select_in_explorer(&mut self, item: &Path) {
        let Some(id) = self.tabs.home().map(|t| t.focused) else { return };
        if let Some(b) = self.panes.explorer_mut(id) {
            b.reveal_item(item);
        }
    }

    /// A file explorer at `at` (which may be on an ssh host), in the configured layout
    /// (`explorer-view`). On a phone (`tab-bar = sidebar`) it starts touch-sized, so its first
    /// frame already has the rows and bars a tap would otherwise switch it to.
    pub(in crate::app) fn explorer_at(&self, ctx: &egui::Context, at: Location) -> FileExplorer {
        let mut b = match at.machine {
            Machine::Local => FileExplorer::new(at.dir),
            Machine::Remote(t) => FileExplorer::new_remote(ctx, t, at.dir),
        };
        b.view = self.cfg.explorer_view;
        b.touch = self.cfg.sidebar();
        b
    }

    /// Split a terminal off `target`, in its directory (and its ssh session, see `follow`).
    pub(in crate::app) fn split(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis) {
        self.open_from(ctx, Some(target), Place::Split(target, axis));
    }

    /// Split a terminal starting in `cwd` (running `command`, else the shell) off `target`.
    pub(in crate::app) fn split_at(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis, cwd: Option<PathBuf>, command: Option<Vec<String>>) {
        let card = self.split_card(target, axis);
        // The new pane starts at the zoom level of the pane it was split from.
        let font_size = self.pane_fonts.get(&target).copied();
        if let Some(new) = self.spawn_pane(ctx, cwd, command, card, font_size) {
            self.attach_split(ctx, target, axis, new);
        }
    }

    /// Split a file explorer off `target`, showing `target`'s directory (on its ssh host, for
    /// a terminal in an `ssh` session), in the same tab.
    pub(in crate::app) fn split_explorer(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis) {
        let at = self.pane_location_or_home(target);
        let b = self.explorer_at(ctx, at);
        let new = self.add_pane(Pane::Explorer(b), None);
        self.attach_split(ctx, target, axis, new);
    }

    /// Ctrl+G: close the shown tab's Changes pane if it has one (focus goes back to the pane
    /// it was opened from), else split one off the focused pane, showing its repository.
    pub(in crate::app) fn toggle_git_diff(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.cur_tab() else { return };
        if let Some((id, origin)) = tab.root.iter().find_map(|id| Some((id, self.panes.diff(id)?.origin))) {
            self.close_pane(ctx, id);
            if let Some(origin) = origin
                && let Some(tab) = self.tab_with(origin)
            {
                tab.focused = origin;
            }
            return;
        }
        let Some(from) = self.focused_pane() else { return };
        self.split_diff(ctx, from, Axis::Horizontal);
    }

    /// Split a Changes pane off `target`, showing the repository of `target`'s directory (on
    /// its ssh host, for a terminal in an `ssh` session).
    pub(in crate::app) fn split_diff(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis) {
        let mut d = GitDiff::new_at(ctx, self.pane_location_or_home(target));
        d.origin = Some(target);
        // The diff starts at the zoom level of the pane it was opened from.
        let new = self.add_pane(Pane::Diff(d), self.pane_fonts.get(&target).copied());
        self.attach_split(ctx, target, axis, new);
    }

    /// Show `path` (picked in Changes pane `pane`) in a Files pane split off it.
    pub(in crate::app) fn reveal_from_diff(&mut self, ctx: &egui::Context, pane: PaneId, path: &Path) {
        let Some(dir) = path.parent().map(Path::to_path_buf) else { return };
        let machine = self.panes.diff(pane).map(|d| d.location().machine).unwrap_or_default();
        let at = Location { machine, dir };
        let mut b = self.explorer_at(ctx, at);
        b.reveal_item(path);
        let new = self.add_pane(Pane::Explorer(b), None);
        self.attach_split(ctx, pane, Axis::Vertical, new);
    }

    /// Where a pane split off `target` will land: the half of its card on the new side.
    fn split_card(&self, target: PaneId, axis: Axis) -> Rect {
        let target = self.cur_tab().and_then(|t| self.sticky.stand_in(&t.root, target, self.pin_room())).unwrap_or(target);
        self.frame
            .card_rects
            .iter()
            .find(|(id, _)| *id == target)
            .map(|&(_, r)| match axis {
                Axis::Horizontal => Rect::from_min_max(Pos2::new(r.center().x + PANE_GAP / 2.0, r.top()), r.max),
                Axis::Vertical => Rect::from_min_max(Pos2::new(r.left(), r.center().y + PANE_GAP / 2.0), r.max),
            })
            .unwrap_or(Rect::NOTHING)
    }

    /// Put `new` beside `target` in whichever tab holds it, and focus it. The new pane slides
    /// out of `target`'s far edge. Split off a pinned pane, it goes with the tab's other
    /// panes, beside the one next to the pinned pane.
    pub(in crate::app) fn attach_split(&mut self, ctx: &egui::Context, target: PaneId, axis: Axis, new: PaneId) {
        let (room, pins) = (self.pin_room(), self.sticky.clone());
        match self.tab_with(target) {
            Some(tab) => {
                match pins.stand_in(&tab.root, target, room) {
                    Some(own) => {
                        tab.root.split(own, axis, new);
                        tab.motion.kick_split(ctx, own, axis, new);
                    }
                    // Only pinned panes here: it gets the space they leave.
                    None => {
                        tab.root = Node::Leaf(new);
                        pins.lay(&mut tab.root);
                        tab.motion.kick_reflow(ctx);
                    }
                }
                tab.focused = new;
                tab.zoomed = false;
            }
            None => self.forget_pane(new),
        }
    }
}
