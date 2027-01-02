//! What an Agents pane asks for, carried out, and where what it opens goes: a tab of its own
//! (a plain click), or the tab on screen (`agents-same-tab-key` held, Shift by default).
//! There it is put beside the pane last worked in, not beside the Agents pane; one open in
//! another tab moves over.

use std::path::PathBuf;

use crate::agents::Request;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;
use crate::app::{App, PANE_GAP};
use crate::pane::{Axis, PaneId, PaneKind};

/// Where an agent or a note picked in an Agents pane opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Opens {
    /// In a tab of its own; one already open is shown where it is.
    OwnTab,
    /// In the tab on screen; one open in another tab moves here.
    ThisTab,
}

impl App {
    /// Do what Agents pane `pane` asked for.
    pub(in crate::app) fn agents_request(&mut self, ctx: &egui::Context, pane: PaneId, request: Request, opens: Opens) {
        match request {
            Request::InThisTab(request) => self.agents_request(ctx, pane, *request, Opens::ThisTab),
            Request::Focus(target) => {
                // A jump that moved nothing (no pane for it, nothing opened) is over.
                let before = (self.focused_pane(), self.tabs.len());
                self.open_agent(ctx, target, opens);
                if (self.focused_pane(), self.tabs.len()) == before
                    && let Some(a) = self.panes.get_mut(pane).and_then(Pane::agents_mut)
                {
                    a.jump_missed();
                }
            }
            Request::Dismiss(target) => self.dismiss_agent(target),
            Request::SpawnSub(parent) => self.spawn_sub_agent(parent),
            Request::OpenNote { folder, file } => self.open_note(ctx, pane, folder, file, opens),
            Request::NewNote { folder } => self.new_note(ctx, pane, folder, opens),
            Request::DeleteNote { folder, file, title, identity } => self.confirm_delete_note(folder, file, title, identity),
            Request::MoveNote { folder, file, title, identity } => self.ask_move_note(folder, file, title, identity),
        }
    }

    /// Show pane `pane`, open already: where it is, or moved into the tab on screen. One that
    /// tab has (a pinned one is in every tab) is only focused.
    pub(in crate::app) fn show_open_pane(&mut self, ctx: &egui::Context, pane: PaneId, opens: Opens) {
        let here = self.cur_tab().filter(|t| !t.contains(pane)).map(|t| (t.uid, self.work_spot(t)));
        let from = self.tabs.all().find(|t| t.contains(pane)).map(|t| t.uid);
        match (opens, here, from) {
            (Opens::ThisTab, Some((here, (target, axis))), Some(from)) => {
                let (room, pins) = (self.pin_room(), self.sticky.clone());
                self.transfer(ctx, pane, from, here, |root| {
                    pins.split(root, target, axis, pane, room);
                    true
                });
            }
            _ => self.focus_pane(pane),
        }
    }

    /// A terminal running `command` in `cwd`, in a tab of its own or split into the tab on
    /// screen, focused: its pane, or `None` if it couldn't be started.
    pub(super) fn open_agent_terminal(
        &mut self,
        ctx: &egui::Context,
        cwd: Option<PathBuf>,
        command: Option<Vec<String>>,
        opens: Opens,
    ) -> Option<PaneId> {
        let before = self.focused_pane();
        match self.cur_tab().filter(|_| opens == Opens::ThisTab).map(|t| self.work_spot(t)) {
            Some((target, axis)) => self.split_at(ctx, target, axis, cwd, command),
            None => self.new_tab(ctx, cwd, command),
        }
        // Either way the new pane, when there is one, has the focus.
        self.focused_pane().filter(|p| Some(*p) != before)
    }

    /// Where a pane opened into `tab` goes: the pane to split, the one last worked in there,
    /// and how: to the right of a wide pane, below a tall one.
    pub(in crate::app) fn work_spot(&self, tab: &Tab) -> (PaneId, Axis) {
        let room = self.pin_room();
        let target = self.pane_to_split(tab);
        let mut rects = Vec::new();
        tab.root.layout(room.area, PANE_GAP, &mut rects, &mut Vec::new());
        let tall = rects.iter().find(|(id, _)| *id == target).is_some_and(|(_, r)| r.height() > r.width());
        (target, if tall { Axis::Vertical } else { Axis::Horizontal })
    }

    /// The pane of `tab` last worked in: the focused one, or while that is an Agents pane, the
    /// one focused before it. A pinned pane isn't split: the one next to it is. Failing those,
    /// the tab's first other pane, and the Agents pane only when there is nothing else to split.
    fn pane_to_split(&self, tab: &Tab) -> PaneId {
        let works = |p: &PaneId| self.pane_kind(*p) != Some(PaneKind::Agents);
        let worked = Some(tab.focused).filter(works).or(tab.last_worked.filter(|p| tab.contains(*p) && works(p)));
        let beside = |p: PaneId| self.sticky.stand_in(&tab.root, p, self.pin_room());
        worked
            .and_then(beside)
            .filter(works)
            .or_else(|| tab.root.iter().filter(works).find(|p| !self.is_sticky(*p)))
            .or_else(|| beside(worked.unwrap_or(tab.focused)))
            .unwrap_or(tab.focused)
    }
}
