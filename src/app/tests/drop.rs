//! Touch drag from the explorer onto a terminal, replayed through egui as egui-winit sends it.

use egui::{Event, Pos2, RawInput, Rect, TouchPhase};

use std::path::Path;

use crate::app::tests::{DESKTOP, SETTLE, TempDir, TestApp, btn};
use crate::pane::{Axis, PaneId};

/// A window after its first frame, and a temporary folder with two files.
fn setup() -> (TestApp, TempDir) {
    let dir = TempDir::new("drop");
    for f in ["alpha.txt", "beta.txt"] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    let mut s = TestApp::new(crate::config::Config::default(), DESKTOP);
    s.frame(vec![]);
    (s, dir)
}

impl TestApp {
    /// One frame of `input`, at the next frame's time and with the window's rect.
    fn frame_with_clock(&mut self, mut input: RawInput) {
        let next = self.input(Vec::new());
        input.screen_rect = next.screen_rect;
        input.time = next.time;
        self.frame_with(input);
    }
    fn card(&self, id: PaneId) -> Rect {
        self.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("pane not shown").1
    }
    fn explorer(&self) -> PaneId {
        *self.app.frame.card_rects.iter().map(|(id, _)| id).find(|id| self.app.panes.explorer(**id).is_some()).unwrap()
    }
    /// Long-press a file in explorer `ex`, drag it onto `target` and lift; was it dropped there?
    fn touch_drop(&mut self, ex: PaneId, target: PaneId, dir: &Path) -> bool {
        self.app.panes.explorer_mut(ex).unwrap().navigate(dir.to_path_buf());
        self.frames(SETTLE);
        let r = self.card(ex);
        let mut start = None;
        'find: for x in [60.0, 120.0] {
            for y in (r.top() as i32 + 40..r.bottom() as i32).step_by(10) {
                let p = Pos2::new(r.left() + x, y as f32);
                self.touch(0, TouchPhase::Start, p);
                self.frames(SETTLE);
                if !self.app.panes.explorer(ex).unwrap().marked.is_empty() {
                    start = Some(p);
                    break 'find;
                }
                self.touch(0, TouchPhase::End, p);
                self.frame(vec![]);
            }
        }
        let start = start.expect("long press never selected an item");
        let end = self.card(target).center();
        for k in 1..=20 {
            self.touch(0, TouchPhase::Move, start + (end - start) * (k as f32 / 20.0));
            assert!(egui::DragAndDrop::has_any_payload(&self.ctx), "drag ended early at step {k}");
        }
        self.touch(0, TouchPhase::End, end);
        self.frame(vec![]);
        // A drop on a terminal types the paths there and focuses it.
        self.app.focused_pane() == Some(target)
    }
}

#[test]
fn touch_drop_files_tab_side_by_side() {
    let (mut s, dir) = setup();
    s.app.toggle_explorer(&s.ctx);
    s.frames(SETTLE);
    let ex = s.explorer();
    let c = s.ctx.clone();
    s.app.split(&c, ex, Axis::Horizontal);
    s.frames(SETTLE);
    let t = s.shown_terminals()[0];
    assert!(s.touch_drop(ex, t, &dir));
}

#[test]
fn touch_drop_files_tab_stacked() {
    let (mut s, dir) = setup();
    s.app.toggle_explorer(&s.ctx);
    s.frames(SETTLE);
    let ex = s.explorer();
    let c = s.ctx.clone();
    s.app.split(&c, ex, Axis::Vertical);
    s.frames(SETTLE);
    let t = s.shown_terminals()[0];
    assert!(s.touch_drop(ex, t, &dir));
}

#[test]
fn touch_drop_explorer_split_in_terminal_tab() {
    let (mut s, dir) = setup();
    s.frames(SETTLE);
    let t1 = s.shown_terminals()[0];
    let c = s.ctx.clone();
    s.app.split(&c, t1, Axis::Vertical);
    s.frames(SETTLE);
    let t2 = *s.shown_terminals().iter().find(|&&t| t != t1).unwrap();
    s.app.split_explorer(&c, t2, Axis::Horizontal);
    s.frames(SETTLE);
    let ex = s.explorer();
    let ok1 = s.touch_drop(ex, t1, &dir);
    let ok2 = s.touch_drop(ex, t2, &dir);
    assert!(ok1 && ok2, "first terminal: {ok1}, second terminal: {ok2}");
}

/// The finger lifts over the terminal, but sway then moves the pointer to the mouse cursor,
/// parked over the explorer: the drop still goes where the finger was.
#[test]
fn touch_drop_ignores_parked_mouse_cursor() {
    let (mut s, dir) = setup();
    s.app.toggle_explorer(&s.ctx);
    s.frames(SETTLE);
    let ex = s.explorer();
    let c = s.ctx.clone();
    s.app.split(&c, ex, Axis::Horizontal);
    s.frames(SETTLE);
    let t = s.shown_terminals()[0];
    s.mouse = Some(s.card(ex).center());
    assert!(s.touch_drop(ex, t, &dir));
}

/// A file dropped from another window where there's no pane (here the title bar) is ignored,
/// even though the explorer has focus: it used to be copied into the explorer's folder.
#[test]
fn drop_outside_every_pane_does_nothing() {
    let (mut s, dir) = setup();
    s.app.toggle_explorer(&s.ctx);
    s.frames(SETTLE);
    let ex = s.explorer();
    s.app.panes.explorer_mut(ex).unwrap().navigate(dir.to_path_buf());
    s.frames(SETTLE);
    assert_eq!(s.app.focused_pane(), Some(ex));
    let source = TempDir::new("drop-src");
    let elsewhere = source.join("elsewhere");
    std::fs::write(&elsewhere, "x").unwrap();
    s.frame_with_clock(RawInput {
        events: vec![Event::PointerMoved(Pos2::new(600.0, 10.0))],
        dropped_files: vec![egui::DroppedFile { path: Some(elsewhere.clone()), ..Default::default() }],
        ..Default::default()
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    s.frames(SETTLE);
    let names: Vec<_> = std::fs::read_dir(&*dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 2, "the drop was copied in: {names:?}");
}

/// Two terminals side by side, settled.
fn two_terminals() -> (TestApp, PaneId, PaneId) {
    let (mut s, _dir) = setup();
    s.frames(SETTLE);
    let left = s.shown_terminals()[0];
    let c = s.ctx.clone();
    s.app.split(&c, left, Axis::Horizontal);
    s.frames(SETTLE);
    let right = *s.shown_terminals().iter().find(|&&t| t != left).unwrap();
    s.app.cur_tab_mut().unwrap().focused = left;
    s.frames(SETTLE);
    (s, left, right)
}

impl TestApp {
    /// The middle of pane `id`'s header, away from its buttons.
    fn header(&self, id: PaneId) -> Pos2 {
        let r = self.card(id);
        Pos2::new(r.left() + 60.0, r.top() + 12.0)
    }
    fn order(&self) -> Vec<PaneId> {
        self.app.cur_tab().unwrap().root.panes()
    }
    /// Press the mouse at `from` (a header) and drag to `to`, still holding the button.
    fn grab(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![btn(from, true)]);
        self.move_to(from, to);
        assert!(self.app.input.pane_drag.is_some(), "header drag never started");
    }
    /// Move the held mouse from `from` to `to`.
    fn move_to(&mut self, from: Pos2, to: Pos2) {
        for k in 1..=20 {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 20.0))]);
        }
    }
    /// Let go of the mouse at `at`, and let everything settle.
    fn release(&mut self, at: Pos2) {
        self.frame(vec![btn(at, false)]);
        self.frames(SETTLE);
    }
    /// Drag from `from` to `to` with the mouse, then let go.
    fn mouse_drag(&mut self, from: Pos2, to: Pos2) {
        self.grab(from, to);
        self.release(to);
    }
    /// Keep still for `secs`.
    fn hold(&mut self, secs: f64) {
        for _ in 0..(secs / 0.016).ceil() as usize {
            self.frame(vec![]);
        }
    }
    fn escape(&mut self) {
        let key = Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        self.frame(vec![key]);
        self.frames(SETTLE);
    }
    /// Where tab `uid` is drawn in the title bar.
    fn tab_at(&self, uid: u64) -> Pos2 {
        self.app.chrome.strip.tab_hits.iter().find(|(u, _)| *u == uid).expect("tab not drawn").1.center()
    }
    fn shown_uid(&self) -> u64 {
        self.app.cur_tab().unwrap().uid
    }
    /// The panes of the tab with `uid`.
    fn panes_of(&self, uid: u64) -> Vec<PaneId> {
        self.app.tabs.iter().find(|t| t.uid == uid).expect("no such tab").root.panes()
    }
}

/// Two terminals side by side in the first tab (shown), and a second tab with one terminal.
/// Returns `(sim, left, right, first tab, second tab, its pane)`.
fn two_tabs() -> (TestApp, PaneId, PaneId, u64, u64, PaneId) {
    let (mut s, left, right) = two_terminals();
    let first = s.shown_uid();
    let c = s.ctx.clone();
    s.app.new_tab(&c, None, None);
    s.frames(SETTLE);
    let (second, lone) = (s.shown_uid(), s.order()[0]);
    s.app.show_tab(0);
    s.frames(SETTLE);
    (s, left, right, first, second, lone)
}

#[test]
fn drag_header_onto_pane_swaps_them() {
    let (mut s, left, right) = two_terminals();
    let (from, to) = (s.header(left), s.card(right).center());
    s.mouse_drag(from, to);
    assert_eq!(s.order(), vec![right, left]);
    assert_eq!(s.app.focused_pane(), Some(left));
    assert!(s.card(left).left() > s.card(right).left());
}

#[test]
fn drag_header_onto_bottom_edge_stacks_them() {
    let (mut s, left, right) = two_terminals();
    let r = s.card(right);
    let (from, to) = (s.header(left), Pos2::new(r.center().x, r.bottom() - 15.0));
    s.mouse_drag(from, to);
    assert_eq!(s.order(), vec![right, left]);
    let Some(crate::app::workspace::layout::Node::Split { axis, .. }) = s.app.cur_tab().map(|t| &t.root) else { panic!("not split") };
    assert_eq!(*axis, Axis::Vertical);
    assert!(s.card(left).top() > s.card(right).bottom());
    assert_eq!(s.app.focused_pane(), Some(left));
}

#[test]
fn drag_header_onto_own_slot_or_escape_cancels() {
    let (mut s, left, right) = two_terminals();
    let from = s.header(left);
    let home = s.card(left).center();
    s.mouse_drag(from, home);
    assert_eq!(s.order(), vec![left, right]);
    assert!(s.app.input.pane_drag.is_none());

    let to = s.card(right).center();
    s.grab(from, to);
    s.escape();
    assert!(s.app.input.pane_drag.is_none());
    s.release(to);
    assert_eq!(s.order(), vec![left, right]);
}

#[test]
fn drag_header_onto_title_bar_opens_a_new_tab() {
    let (mut s, left, right) = two_terminals();
    let first = s.shown_uid();
    let from = s.header(left);
    s.mouse_drag(from, Pos2::new(600.0, 10.0));
    assert_eq!(s.app.tabs.len(), 2);
    assert_ne!(s.shown_uid(), first);
    assert_eq!(s.order(), vec![left]);
    assert_eq!(s.panes_of(first), vec![right]);
}

#[test]
fn a_lone_pane_has_nowhere_new_to_go() {
    let (mut s, _dir) = setup();
    s.frames(SETTLE);
    let only = s.shown_terminals()[0];
    let from = s.header(only);
    s.frame(vec![Event::PointerMoved(from)]);
    s.frame(vec![btn(from, true)]);
    s.move_to(from, Pos2::new(600.0, 10.0));
    assert!(s.app.input.pane_drag.is_none(), "a tab's only pane, with no other tab, can't be dragged");
    s.release(Pos2::new(600.0, 10.0));
    assert_eq!(s.app.tabs.len(), 1);
}

#[test]
fn drop_straight_onto_a_tab_moves_the_pane_there() {
    let (mut s, left, right, first, second, lone) = two_tabs();
    let (from, to) = (s.header(left), s.tab_at(second));
    s.mouse_drag(from, to);
    assert_eq!(s.shown_uid(), second);
    assert_eq!(s.panes_of(second), vec![lone, left]);
    assert_eq!(s.panes_of(first), vec![right]);
    assert_eq!(s.app.focused_pane(), Some(left));
}

#[test]
fn holding_over_a_tab_opens_it_to_place_the_pane() {
    let (mut s, left, right, first, second, lone) = two_tabs();
    let (from, tab) = (s.header(left), s.tab_at(second));
    s.grab(from, tab);
    assert_eq!(s.shown_uid(), first, "opened before the delay");
    s.hold(crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    assert_eq!(s.shown_uid(), second);
    s.frames(SETTLE);
    // Onto the left edge of the lone pane there.
    let r = s.card(lone);
    let to = Pos2::new(r.left() + 20.0, r.center().y);
    s.move_to(tab, to);
    s.release(to);
    assert_eq!(s.shown_uid(), second);
    assert_eq!(s.panes_of(second), vec![left, lone]);
    assert_eq!(s.panes_of(first), vec![right]);
    assert!(s.card(left).right() < s.card(lone).left());
}

#[test]
fn escape_after_opening_another_tab_goes_back() {
    let (mut s, left, right, first, second, lone) = two_tabs();
    let (from, tab) = (s.header(left), s.tab_at(second));
    s.grab(from, tab);
    s.hold(crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    assert_eq!(s.shown_uid(), second);
    s.escape();
    s.release(tab);
    assert_eq!(s.shown_uid(), first);
    assert_eq!(s.panes_of(first), vec![left, right]);
    assert_eq!(s.panes_of(second), vec![lone]);
}

#[test]
fn moving_a_tabs_last_pane_away_closes_the_tab_but_keeps_the_pane() {
    let (mut s, left, right, first, second, lone) = two_tabs();
    s.app.show_tab(1);
    s.frames(SETTLE);
    let (from, tab) = (s.header(lone), s.tab_at(first));
    s.grab(from, tab);
    s.hold(crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    assert_eq!(s.shown_uid(), first);
    s.frames(SETTLE);
    let r = s.card(right);
    let to = Pos2::new(r.center().x, r.bottom() - 15.0);
    s.move_to(tab, to);
    s.release(to);
    assert_eq!(s.app.tabs.len(), 1);
    assert!(s.app.tabs.iter().all(|t| t.uid != second));
    assert_eq!(s.panes_of(first), vec![left, right, lone]);
    assert!(s.app.panes.is_terminal(lone), "the terminal was closed");
}

#[test]
fn touch_drag_header_swaps() {
    let (mut s, left, right) = two_terminals();
    let (from, to) = (s.header(left), s.card(right).center());
    s.touch(0, TouchPhase::Start, from);
    for k in 1..=20 {
        s.touch(0, TouchPhase::Move, from + (to - from) * (k as f32 / 20.0));
    }
    s.touch(0, TouchPhase::End, to);
    s.frames(SETTLE);
    assert_eq!(s.order(), vec![right, left]);
}

#[test]
fn keyboard_swap_with_neighbor() {
    let (mut s, left, right) = two_terminals();
    let c = s.ctx.clone();
    s.app.apply(&c, crate::app::actions::Action::Swap(crate::pane::Direction::Right));
    s.frames(SETTLE);
    assert_eq!(s.order(), vec![right, left]);
    assert_eq!(s.app.focused_pane(), Some(left));
}

/// Two tabs of one terminal each (the first shown): `(sim, first, its pane, second, its pane)`.
fn two_lone_tabs() -> (TestApp, u64, PaneId, u64, PaneId) {
    let (mut s, _dir) = setup();
    s.frames(SETTLE);
    let (first, a) = (s.shown_uid(), s.order()[0]);
    let c = s.ctx.clone();
    s.app.new_tab(&c, None, None);
    s.frames(SETTLE);
    let (second, b) = (s.shown_uid(), s.order()[0]);
    s.app.show_tab(0);
    s.frames(SETTLE);
    (s, first, a, second, b)
}

#[test]
fn lone_pane_dropped_on_a_lone_tab_merges_them() {
    let (mut s, first, a, second, b) = two_lone_tabs();
    let (from, to) = (s.header(a), s.tab_at(second));
    s.mouse_drag(from, to);
    assert_eq!(s.app.tabs.len(), 1, "the emptied tab stayed");
    assert!(s.app.tabs.iter().all(|t| t.uid != first));
    assert_eq!(s.panes_of(second), vec![b, a]);
}

#[test]
fn lone_pane_placed_in_a_lone_tab_merges_them() {
    let (mut s, first, a, second, b) = two_lone_tabs();
    let (from, tab) = (s.header(a), s.tab_at(second));
    s.grab(from, tab);
    s.hold(crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    assert_eq!(s.shown_uid(), second);
    s.frames(SETTLE);
    let r = s.card(b);
    let to = Pos2::new(r.center().x, r.bottom() - 15.0);
    s.move_to(tab, to);
    s.release(to);
    assert_eq!(s.app.tabs.len(), 1, "the emptied tab stayed");
    assert!(s.app.tabs.iter().all(|t| t.uid != first));
    assert_eq!(s.panes_of(second), vec![b, a]);
}

#[test]
fn lone_pane_dropped_mid_pane_in_a_lone_tab_merges_them() {
    let (mut s, first, a, second, b) = two_lone_tabs();
    let (from, tab) = (s.header(a), s.tab_at(second));
    s.grab(from, tab);
    s.hold(crate::app::workspace::pane_drag::SPRING_DELAY + 0.1);
    s.frames(SETTLE);
    let to = s.card(b).center();
    s.move_to(tab, to);
    s.release(to);
    assert_eq!(s.app.tabs.len(), 1, "the emptied tab stayed");
    assert!(s.app.tabs.iter().all(|t| t.uid != first));
    assert_eq!(s.panes_of(second), vec![b, a]);
}
