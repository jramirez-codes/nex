//! Where panes and tabs are drawn, and a pane's header dragged with the mouse: what the tests
//! that move panes (terminals in `input/drop`, notes in `notes/panes`) share.

use egui::{Event, Pos2, Rect};

use crate::app::tests::{SETTLE, STEP, TestApp, btn};
use crate::pane::PaneId;

/// The frames the held mouse takes to get from one place to another.
const MOVE_FRAMES: usize = 20;

impl TestApp {
    /// The card pane `id` is drawn in.
    pub(in crate::app) fn card(&self, id: PaneId) -> Rect {
        self.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("pane not shown").1
    }

    /// The middle of pane `id`'s header, away from its buttons.
    pub(in crate::app) fn header(&self, id: PaneId) -> Pos2 {
        let r = self.card(id);
        Pos2::new(r.left() + 60.0, r.top() + 12.0)
    }

    /// The shown tab's panes, in layout order.
    pub(in crate::app) fn order(&self) -> Vec<PaneId> {
        self.app.cur_tab().unwrap().root.panes()
    }

    /// Where tab `uid` is drawn in the title bar.
    pub(in crate::app) fn tab_at(&self, uid: u64) -> Pos2 {
        self.app.chrome.strip.tab_hits.iter().find(|(u, _)| *u == uid).expect("tab not drawn").1.center()
    }

    /// The shown tab's uid.
    pub(in crate::app) fn shown_uid(&self) -> u64 {
        self.app.cur_tab().unwrap().uid
    }

    /// The panes of the tab with `uid`.
    pub(in crate::app) fn panes_of(&self, uid: u64) -> Vec<PaneId> {
        self.app.tabs.iter().find(|t| t.uid == uid).expect("no such tab").root.panes()
    }

    /// Press the mouse at `from` (a header) and drag to `to`, still holding the button.
    pub(in crate::app) fn grab(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![btn(from, true)]);
        self.move_to(from, to);
        assert!(self.app.input.pane_drag.is_some(), "header drag never started");
    }

    /// Move the held mouse from `from` to `to`.
    pub(in crate::app) fn move_to(&mut self, from: Pos2, to: Pos2) {
        for k in 1..=MOVE_FRAMES {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / MOVE_FRAMES as f32))]);
        }
    }

    /// Let go of the mouse at `at`, and let everything settle.
    pub(in crate::app) fn release(&mut self, at: Pos2) {
        self.frame(vec![btn(at, false)]);
        self.frames(SETTLE);
    }

    /// Drag from `from` to `to` with the mouse, then let go.
    pub(in crate::app) fn mouse_drag(&mut self, from: Pos2, to: Pos2) {
        self.grab(from, to);
        self.release(to);
    }

    /// Keep still for `secs`.
    pub(in crate::app) fn hold(&mut self, secs: f64) {
        for _ in 0..(secs / STEP).ceil() as usize {
            self.frame(vec![]);
        }
    }
}
