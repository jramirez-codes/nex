//! The window as a `Session`: what the session file records of its tabs and panes.

use crate::app::App;
use crate::app::restore::saved::restore_dir;
use crate::app::workspace::layout::Node;
use crate::app::workspace::tabs::tab::Tab;
use crate::pane::{Direction, PaneKind};
use crate::session::{PaneNode, PaneState, Session, TabState};

/// What a snapshot asks of the resume reads: for the leaf numbered `leaf` (every leaf of every
/// tab counts, tabs in order then the Files tab, each tree left to right, a pinned pane each
/// time it appears), the command `argv` of job `pid` rewritten to resume its conversation.
pub(super) type Resume<'a> = &'a mut dyn FnMut(usize, &[String], u32) -> Option<Vec<String>>;

impl App {
    /// The window as it is now, or `None` once every tab is closed.
    pub(in crate::app) fn snapshot_session(&self) -> Option<Session> {
        self.snapshot_with(&mut |_, argv, pid| crate::agents::local::resume_command(argv, pid))
    }

    /// [`snapshot_session`](Self::snapshot_session) with `resume` doing the resume reads.
    pub(super) fn snapshot_with(&self, resume: Resume) -> Option<Session> {
        #[cfg(test)]
        self.session.snapshots.set(self.session.snapshots.get() + 1);
        let leaf = &mut 0;
        // Where a tab's panes share a pin's band, its tree may not tell the pin's place.
        let places = self.tabs.all().any(|t| self.sticky.shared(&t.root));
        let tabs: Vec<TabState> = self.tabs.iter().map(|t| self.tab_state(t, places, leaf, resume)).collect();
        let explorer = self.tabs.home().map(|t| self.tab_state(t, places, leaf, resume));
        if tabs.is_empty() && explorer.is_none() {
            return None;
        }
        Some(Session { tabs, active: self.tabs.active(), explorer, explorer_active: self.tabs.home_shown() })
    }

    fn tab_state(&self, tab: &Tab, places: bool, leaf: &mut usize, resume: Resume) -> TabState {
        let focused = tab.root.iter().position(|p| p == tab.focused).unwrap_or(0);
        TabState { root: self.pane_node(&tab.root, places, leaf, resume), focused, zoomed: tab.zoomed }
    }

    fn pane_node(&self, node: &Node, places: bool, leaf: &mut usize, resume: Resume) -> PaneNode {
        match node {
            Node::Leaf(id) => {
                let n = *leaf;
                *leaf += 1;
                let sticky = self.sticky.position(*id).map(|i| i as u32);
                let place = self.sticky.place(*id).filter(|_| places);
                if self.panes.get(*id).is_none()
                    && let Some(p) = self.session.pending.panes.iter().find(|p| p.id == *id)
                {
                    return PaneNode::Leaf(Self::pending_state(&p.state, sticky, place));
                }
                let note = self.panes.note(*id);
                PaneNode::Leaf(PaneState {
                    kind: self.pane_kind(*id).unwrap_or(PaneKind::Terminal),
                    // A note's folder is its own, on its host when it has one.
                    cwd: note.map(|n| Some(n.dir().to_path_buf())).unwrap_or_else(|| self.pane_cwd(*id)),
                    font_size: self.pane_fonts.get(id).copied(),
                    command: self.panes.terminal(*id).and_then(|t| t.running_command(|argv, pid| resume(n, argv, pid))),
                    sticky,
                    place,
                    note: note.map(|n| n.file().to_string()),
                    note_host: note.and_then(|n| n.folder().host()).map(|h| h.target.clone()),
                })
            }
            Node::Split { axis, ratio, a, b } => {
                let a = Box::new(self.pane_node(a, places, leaf, resume));
                PaneNode::Split { axis: *axis, ratio: *ratio, a, b: Box::new(self.pane_node(b, places, leaf, resume)) }
            }
        }
    }

    /// What the pane saved as `saved` and not opened yet would report once opened.
    fn pending_state(saved: &PaneState, sticky: Option<u32>, place: Option<(Direction, f32)>) -> PaneState {
        let agents = saved.kind == PaneKind::Agents;
        PaneState {
            kind: saved.kind,
            // A note's folder is where its file is: it isn't moved to one that exists.
            cwd: if saved.kind == PaneKind::Note { saved.cwd.clone() } else { (!agents).then(|| restore_dir(saved.cwd.as_ref())) },
            font_size: if agents { None } else { saved.font_size },
            command: if saved.kind == PaneKind::Terminal { saved.command.clone() } else { None },
            sticky,
            place,
            note: saved.note.clone(),
            note_host: saved.note_host.clone(),
        }
    }
}
