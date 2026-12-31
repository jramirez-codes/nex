//! What pinned panes do to each other (nothing: each keeps its size when another is pinned or
//! moved) and to panes brought to them from another tab, and that none glides on a switch to a
//! tab where it has the same place (`switch.rs` has those where it hasn't).

use egui::Rect;

use crate::app::actions::Action;
use crate::app::tests::{DESKTOP, SETTLE, TestApp, quiet_shell};
use crate::pane::{Axis, Direction, PaneId};

fn focused(s: &TestApp) -> PaneId {
    s.app.focused_pane().unwrap()
}

fn split(s: &mut TestApp, axis: Axis) -> PaneId {
    s.act(Action::Split(axis));
    focused(s)
}

/// A tab split in two with its right pane pinned: `(window, left, pin)`.
fn pinned() -> (TestApp, PaneId, PaneId) {
    let mut s = TestApp::new(quiet_shell(), DESKTOP);
    s.frames(3);
    let left = focused(&s);
    let pin = split(&mut s, Axis::Horizontal);
    s.act(Action::ToggleSticky(pin));
    (s, left, pin)
}

/// Where the shown tab's motion drew pane `id` last frame, mid-glide or not.
fn drawn(s: &TestApp, id: PaneId) -> Rect {
    s.app.cur_tab().unwrap().motion.drawn(id).expect("not drawn")
}

#[test]
fn a_pane_from_another_tab_dropped_on_a_pin_goes_to_the_tab_shown() {
    for only in [true, false] {
        for dir in [Direction::Left, Direction::Right, Direction::Up, Direction::Down] {
            let (mut s, left, pin) = pinned();
            let pane = if only {
                left
            } else {
                s.act(Action::FocusPane(left));
                split(&mut s, Axis::Vertical)
            };
            let a = s.shown_uid();
            s.act(Action::NewTab);
            let b = s.shown_uid();
            s.act(Action::MovePane(pane, pin, dir));
            assert_eq!(s.shown_uid(), b);
            assert_eq!(focused(&s), pane);
            assert!(s.panes_of(b).contains(&pane), "{dir:?}: not in the tab shown");
            // A tab whose only own pane left closes.
            assert_eq!(s.app.tabs.index_of_uid(a).is_none(), only);
            assert_eq!(s.app.tabs.iter().filter(|t| t.contains(pane)).count(), 1, "{dir:?}: still in the other tab");
        }
    }
}

#[test]
fn a_pane_held_over_another_tab_then_dropped_on_its_pin_lands_there() {
    let (mut s, left, pin) = pinned();
    s.act(Action::FocusPane(left));
    let pane = split(&mut s, Axis::Vertical);
    let a = s.shown_uid();
    s.act(Action::NewTab);
    let b = s.shown_uid();
    s.act(Action::GotoTab(0));
    s.frames(SETTLE);
    let (from, over) = (s.header(pane), s.tab_at(b));
    s.grab(from, over);
    s.hold(1.0);
    assert_eq!(s.shown_uid(), b, "the tab held over opened");
    let on_pin = s.card(pin).center();
    s.move_to(over, on_pin);
    s.release(on_pin);
    assert!(s.panes_of(b).contains(&pane) && !s.panes_of(a).contains(&pane));
}

#[test]
fn a_pin_moved_while_a_tab_was_hidden_is_in_place_when_a_pane_is_sent_there() {
    let (mut s, left, pin) = pinned();
    s.act(Action::FocusPane(left));
    let pane = split(&mut s, Axis::Vertical);
    s.act(Action::NewTab);
    let b = s.shown_uid();
    s.frames(SETTLE);
    let old = drawn(&s, pin);
    s.act(Action::GotoTab(0));
    s.act(Action::MovePane(pin, left, Direction::Left));
    s.frames(SETTLE);
    let place = drawn(&s, pin);
    assert!((place.left() - old.left()).abs() > 100.0, "{old:?} {place:?}");
    s.app.pending.push(Action::PaneToTab(pane, b));
    let mut others_moved = false;
    for i in 0..SETTLE {
        s.frame(Vec::new());
        if s.shown_uid() == b && s.app.frame.card_rects.iter().any(|&(id, _)| id == pane) {
            assert_eq!(drawn(&s, pin), place, "frame {i}");
            others_moved |= drawn(&s, pane) != s.card(pane);
        }
    }
    assert_eq!(s.shown_uid(), b);
    assert!(others_moved, "animations are on");
}

#[test]
fn a_pin_made_while_a_tab_was_hidden_does_not_grow_in_there() {
    let (mut s, left, _) = pinned();
    s.act(Action::FocusPane(left));
    let (low, pane) = (split(&mut s, Axis::Vertical), split(&mut s, Axis::Vertical));
    s.act(Action::NewTab);
    let b = s.shown_uid();
    s.frames(SETTLE);
    s.act(Action::GotoTab(0));
    s.act(Action::ToggleSticky(low));
    s.frames(SETTLE);
    let place = drawn(&s, low);
    s.app.pending.push(Action::PaneToTab(pane, b));
    for _ in 0..SETTLE {
        s.frame(Vec::new());
        if s.app.frame.card_rects.iter().any(|&(id, _)| id == pane) && s.shown_uid() == b {
            assert_eq!(drawn(&s, low), place);
        }
    }
    assert_eq!(s.shown_uid(), b);
}

#[test]
fn pinning_a_pane_leaves_the_other_pins_their_size() {
    let (mut s, left, pin) = pinned();
    s.act(Action::FocusPane(left));
    let wide = split(&mut s, Axis::Horizontal);
    // Nearly all of what the pin leaves.
    s.act(Action::FocusPane(left));
    for _ in 0..12 {
        s.act(Action::ResizeSplit(Direction::Left));
    }
    let was = s.card(pin);
    s.act(Action::ToggleSticky(wide));
    s.frames(SETTLE);
    assert_eq!(s.app.sticky.ids(), vec![pin, wide]);
    assert_eq!(s.card(pin), was);
}

/// Two pins, `right` half the window wide and `low` along the bottom, most of its height:
/// `(window, own pane, right, low)`.
fn right_and_low() -> (TestApp, PaneId, PaneId, PaneId) {
    let (mut s, left, right) = pinned();
    s.act(Action::FocusPane(left));
    let low = split(&mut s, Axis::Vertical);
    s.act(Action::ToggleSticky(low));
    for _ in 0..6 {
        s.act(Action::ResizeSplit(Direction::Up));
    }
    s.frames(SETTLE);
    assert!(s.card(low).height() > DESKTOP.y * 0.6);
    (s, left, right, low)
}

#[test]
fn moving_a_pin_onto_another_axis_leaves_the_other_pins_their_size() {
    let (mut s, left, right, low) = right_and_low();
    let was = s.card(right);
    s.act(Action::MovePane(low, left, Direction::Left));
    s.frames(SETTLE);
    assert_eq!(s.card(low).left(), s.app.frame.content_area.left());
    assert_eq!(s.card(right), was);
}

#[test]
fn swapping_a_pin_onto_another_axis_leaves_the_other_pins_their_size() {
    let (mut s, left, right, low) = right_and_low();
    // Two own panes side by side: the left one's nearest side is the left.
    s.act(Action::FocusPane(left));
    split(&mut s, Axis::Horizontal);
    let was = s.card(right);
    s.act(Action::SwapPanes(low, left));
    s.frames(SETTLE);
    assert_eq!(s.card(low).left(), s.app.frame.content_area.left());
    assert!(s.card(low).height() > DESKTOP.y * 0.8, "along the whole side");
    assert_eq!(s.card(right), was);
}
