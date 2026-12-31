//! Panes sharing a pinned pane's band: dropped above or below it, in its own column.

use crate::app::tests::input::pins::*;

/// 15 points inside the `side` edge of `r`.
fn inside(r: Rect, side: Direction) -> Pos2 {
    match side {
        Direction::Left => Pos2::new(r.left() + 15.0, r.center().y),
        Direction::Right => Pos2::new(r.right() - 15.0, r.center().y),
        Direction::Up => Pos2::new(r.center().x, r.top() + 15.0),
        Direction::Down => Pos2::new(r.center().x, r.bottom() - 15.0),
    }
}

/// Drag `pane` by its header onto the `side` edge of `target`, both in the shown tab.
fn drag_onto(s: &mut TestApp, pane: PaneId, target: PaneId, side: Direction) {
    let (from, to) = (s.header(pane), inside(s.card(target), side));
    s.grab(from, to);
    let_go(s, pane, to);
}

/// Let go of `pane`, held at `at`: the other panes end up where the preview had them.
fn let_go(s: &mut TestApp, pane: PaneId, at: Pos2) {
    s.frames(SETTLE);
    let motion = &s.app.cur_tab().unwrap().motion;
    let others = s.app.frame.card_rects.iter().filter(|&&(p, _)| p != pane);
    let previewed: Vec<_> = others.map(|&(p, _)| (p, motion.drawn(p).expect("not drawn"))).collect();
    s.release(at);
    for (id, was) in previewed {
        assert!(close(s.card(id), was), "pane {id} previewed at {was:?}, landed at {:?}", s.card(id));
    }
}

fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() <= 1.0 && (a.max - b.max).length() <= 1.0
}

fn shared(s: &TestApp, tab: usize) -> bool {
    s.app.sticky.shared(&s.app.tabs[tab].root)
}

/// The panes of terminal tab `tab` outside every band.
fn outside(s: &TestApp, tab: usize) -> Vec<PaneId> {
    s.app.sticky.outside(&s.app.tabs[tab].root).map_or_else(Vec::new, |n| n.panes())
}

fn sorted(s: &TestApp, tab: usize) -> Vec<PaneId> {
    let mut panes = s.app.tabs[tab].root.panes();
    panes.sort_unstable();
    panes
}

/// The one pin's band, the same in every tab.
fn the_band(s: &TestApp) -> Rect {
    everywhere_the_same(s)[0].1
}

/// Make a second tab and go back to the first.
fn second_tab(s: &mut TestApp) {
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    s.frames(SETTLE);
}

/// `[left | mid | pin]` and a second tab, the first shown: `(window, left, mid, pin)`.
fn three() -> (TestApp, PaneId, PaneId, PaneId) {
    let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
    s.act(Action::FocusPane(left));
    let mid = split(&mut s, Axis::Horizontal);
    second_tab(&mut s);
    (s, left, mid, pin)
}

/// [`three`] with `mid` below the pin in its band.
fn sharing() -> (TestApp, PaneId, PaneId, PaneId) {
    let (mut s, left, mid, pin) = three();
    s.act(Action::MovePane(mid, pin, Direction::Down));
    s.frames(SETTLE);
    assert!(shared(&s, 0));
    (s, left, mid, pin)
}

/// `a` is above `b` in the one column, which is the band.
fn assert_stacked(s: &TestApp, a: PaneId, b: PaneId, band: Rect) {
    let (a, b) = (rect_in(s, 0, a), rect_in(s, 0, b));
    for r in [a, b] {
        assert!((r.left() - band.left()).abs() < 1.0 && (r.right() - band.right()).abs() < 1.0, "{r:?} in {band:?}");
    }
    assert!(a.bottom() < b.top(), "{a:?} isn't above {b:?}");
}

#[test]
fn dropped_on_the_bottom_edge_it_shares_the_pins_column_in_that_tab_only() {
    let (mut s, left, mid, pin) = three();
    let whole = rect_in(&s, 1, pin);
    let band = the_band(&s);
    drag_onto(&mut s, mid, pin, Direction::Down);
    assert!(shared(&s, 0) && !shared(&s, 1));
    assert_eq!(the_band(&s), band);
    assert_stacked(&s, pin, mid, band);
    let (p, m, l) = (rect_in(&s, 0, pin), rect_in(&s, 0, mid), rect_in(&s, 0, left));
    assert!((p.height() - m.height()).abs() <= 2.0, "{p:?} {m:?}");
    assert!((l.height() - band.height()).abs() < 1.0 && l.right() < band.left(), "{l:?}");
    assert_eq!(outside(&s, 0), vec![left]);
    assert_eq!(rect_in(&s, 1, pin), whole);
}

#[test]
fn the_only_other_pane_dropped_under_the_pin_leaves_both_full_width() {
    let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
    second_tab(&mut s);
    let (place, other) = (s.app.sticky.place(pin), rect_in(&s, 1, pin));
    drag_onto(&mut s, left, pin, Direction::Down);
    assert!(shared(&s, 0));
    assert_stacked(&s, pin, left, s.app.frame.content_area);
    assert_eq!(s.app.sticky.place(pin), place);
    assert_eq!(rect_in(&s, 1, pin), other);
    everywhere_the_same(&s);
}

#[test]
fn a_pane_held_over_another_tab_and_dropped_under_its_pin_shares_the_band_there() {
    let (mut s, left, extra, pin) = three();
    let a = s.shown_uid();
    s.act(Action::GotoTab(1));
    let b = s.shown_uid();
    s.act(Action::GotoTab(0));
    s.frames(SETTLE);
    let (from, over) = (s.header(extra), s.tab_at(b));
    s.grab(from, over);
    s.hold(1.0);
    assert_eq!(s.shown_uid(), b, "the tab held over opened");
    let under = inside(s.card(pin), Direction::Down);
    s.move_to(over, under);
    let_go(&mut s, extra, under);
    assert!(s.panes_of(b).contains(&extra) && !s.panes_of(a).contains(&extra));
    assert_eq!(s.panes_of(a).len(), 2);
    assert!(shared(&s, 1) && !shared(&s, 0));
    let (p, e, band) = (rect_in(&s, 1, pin), rect_in(&s, 1, extra), the_band(&s));
    assert!(e.top() > p.bottom() && (e.left() - p.left()).abs() < 1.0 && (e.width() - band.width()).abs() < 1.0, "{p:?} {e:?}");
    assert!(outside(&s, 0).contains(&left));
}

#[test]
fn dropped_on_the_top_edge_it_goes_above_the_pin() {
    let (mut s, _, mid, pin) = three();
    let band = the_band(&s);
    drag_onto(&mut s, mid, pin, Direction::Up);
    assert!(shared(&s, 0));
    assert_eq!(the_band(&s), band);
    assert_stacked(&s, mid, pin, band);
}

#[test]
fn dropped_on_the_pins_inner_or_outer_edge_it_stays_outside_the_band() {
    for side in [Direction::Left, Direction::Right] {
        let (mut s, left, mid, pin) = three();
        let band = the_band(&s);
        drag_onto(&mut s, left, pin, side);
        assert!(!shared(&s, 0), "{side:?}");
        assert_eq!(the_band(&s), band, "{side:?}");
        let mut out = outside(&s, 0);
        out.sort_unstable();
        assert_eq!(out, vec![left, mid], "{side:?}");
    }
}

#[test]
fn from_another_tab_the_pins_middle_does_not_share_the_band() {
    let (mut s, _, extra, pin) = three();
    let b = s.app.tabs[1].uid;
    let (from, over) = (s.header(extra), s.tab_at(b));
    s.grab(from, over);
    s.hold(1.0);
    assert_eq!(s.shown_uid(), b);
    let middle = s.card(pin).center();
    s.move_to(over, middle);
    s.release(middle);
    assert!(s.panes_of(b).contains(&extra));
    assert!(!shared(&s, 1));
    everywhere_the_same(&s);
}

#[test]
fn from_the_same_tab_the_pins_middle_still_moves_the_pin() {
    let (mut s, left, _, pin) = three();
    let (from, middle) = (s.header(left), s.card(pin).center());
    s.mouse_drag(from, middle);
    assert_eq!(s.app.sticky.place(pin).unwrap().0, Direction::Left);
    assert!(!shared(&s, 0));
    everywhere_the_same(&s);
}

#[test]
fn dropped_on_an_edge_of_a_pane_in_the_band_it_lands_beside_it_in_the_band() {
    for side in [Direction::Down, Direction::Left] {
        let (mut s, left, mid, pin) = sharing();
        s.act(Action::FocusPane(left));
        let other = split(&mut s, Axis::Vertical);
        s.frames(SETTLE);
        let band = the_band(&s);
        drag_onto(&mut s, other, mid, side);
        assert_eq!(the_band(&s), band, "{side:?}");
        assert_eq!(outside(&s, 0), vec![left], "{side:?}");
        let (p, m, o) = (rect_in(&s, 0, pin), rect_in(&s, 0, mid), rect_in(&s, 0, other));
        assert!((p.width() - band.width()).abs() < 1.0, "{side:?}: {p:?}");
        assert!(band.expand(1.0).contains_rect(o), "{side:?}: {o:?} outside {band:?}");
        match side {
            Direction::Down => assert!(o.top() > m.bottom() && (o.width() - m.width()).abs() < 1.0, "{m:?} {o:?}"),
            _ => assert!(o.right() < m.left() && (o.height() - m.height()).abs() < 1.0, "{m:?} {o:?}"),
        }
    }
}

/// The divider of the shown tab split along `axis`: its middle.
fn divider(s: &TestApp, axis: Axis) -> Pos2 {
    let mut dividers = Vec::new();
    s.app.tabs[0].root.layout(s.app.frame.content_area, PANE_GAP, &mut Vec::new(), &mut dividers);
    dividers.iter().find(|d| d.axis == axis).expect("no such divider").rect.center()
}

#[test]
fn the_divider_inside_the_band_is_the_tabs_own_and_the_bands_is_every_tabs() {
    let (mut s, _, mid, pin) = sharing();
    let (tall, other, band) = (rect_in(&s, 0, pin), rect_in(&s, 1, pin), the_band(&s));
    let from = divider(&s, Axis::Vertical);
    s.drag(from, from + Vec2::new(0.0, 60.0), 5, 0);
    s.frames(SETTLE);
    let taller = rect_in(&s, 0, pin);
    assert!(taller.height() > tall.height() + 40.0, "{tall:?} to {taller:?}");
    assert_eq!(rect_in(&s, 1, pin), other);
    assert_eq!(the_band(&s), band);

    let from = divider(&s, Axis::Horizontal);
    s.drag(from, from - Vec2::new(60.0, 0.0), 5, 0);
    s.frames(SETTLE);
    let wider = the_band(&s);
    assert!(wider.width() > band.width() + 40.0, "{band:?} to {wider:?}");
    assert!((rect_in(&s, 1, pin).width() - wider.width()).abs() < 1.0);
    assert!(shared(&s, 0));

    s.act(Action::Equalize);
    let (p, m) = (rect_in(&s, 0, pin), rect_in(&s, 0, mid));
    assert!((p.height() - m.height()).abs() <= 2.0, "{p:?} {m:?}");
    assert!((the_band(&s).width() - wider.width()).abs() < 1.0);
}

#[test]
fn closing_the_last_pane_in_the_band_gives_the_pin_all_of_it() {
    let (mut s, _, mid, pin) = sharing();
    s.act(Action::ClosePane(mid));
    s.frames(SETTLE);
    assert!(!shared(&s, 0));
    assert_eq!(rect_in(&s, 0, pin), the_band(&s));
}

#[test]
fn dragging_the_last_pane_out_of_the_band_gives_the_pin_all_of_it() {
    let (mut s, left, mid, pin) = sharing();
    drag_onto(&mut s, mid, left, Direction::Down);
    assert!(!shared(&s, 0));
    assert_eq!(rect_in(&s, 0, pin), the_band(&s));
    assert!(outside(&s, 0).contains(&mid));
}

#[test]
fn moving_the_pin_to_another_side_leaves_its_company_outside_the_band() {
    let (mut s, left, mid, pin) = sharing();
    let panes = sorted(&s, 0);
    s.act(Action::MovePane(pin, left, Direction::Left));
    s.frames(SETTLE);
    assert_eq!(s.app.sticky.place(pin).unwrap().0, Direction::Left);
    assert_eq!(sorted(&s, 0), panes);
    assert!(!shared(&s, 0) && outside(&s, 0).contains(&mid));
    everywhere_the_same(&s);
}

#[test]
fn swapping_the_pin_away_leaves_its_company_outside_the_band() {
    let (mut s, left, mid, pin) = sharing();
    let panes = sorted(&s, 0);
    s.act(Action::SwapPanes(pin, left));
    s.frames(SETTLE);
    assert_eq!(s.app.sticky.place(pin).unwrap().0, Direction::Left);
    assert_eq!(sorted(&s, 0), panes);
    assert!(!shared(&s, 0) && outside(&s, 0).contains(&mid));
    everywhere_the_same(&s);
}

#[test]
fn swapping_the_pin_with_its_company_exchanges_them_in_the_band() {
    let (mut s, _, mid, pin) = sharing();
    let (p, m, band) = (rect_in(&s, 0, pin), rect_in(&s, 0, mid), the_band(&s));
    s.act(Action::SwapPanes(pin, mid));
    s.frames(SETTLE);
    assert!(close(rect_in(&s, 0, pin), m) && close(rect_in(&s, 0, mid), p));
    assert_eq!(the_band(&s), band);
}

#[test]
fn the_pin_dragged_under_its_company_moves_along_the_band() {
    let (mut s, _, mid, pin) = sharing();
    let band = the_band(&s);
    drag_onto(&mut s, pin, mid, Direction::Down);
    assert_eq!(the_band(&s), band);
    assert_stacked(&s, mid, pin, band);
}

#[test]
fn unpinning_the_pin_moves_nothing_in_the_tab_shown() {
    let (mut s, left, mid, pin) = sharing();
    let was: Vec<_> = [left, mid, pin].map(|id| (id, rect_in(&s, 0, id))).into();
    s.act(Action::ToggleSticky(pin));
    s.frames(SETTLE);
    assert!(s.app.sticky.is_empty());
    for (id, r) in was {
        assert!(close(rect_in(&s, 0, id), r), "pane {id} was at {r:?}, is at {:?}", rect_in(&s, 0, id));
    }
    assert!(!s.app.tabs[1].root.contains(pin));
}

#[test]
fn closing_the_pin_leaves_its_company_in_the_tab() {
    let (mut s, left, mid, pin) = sharing();
    s.act(Action::ClosePane(pin));
    s.frames(SETTLE);
    assert!(s.app.sticky.is_empty());
    let mut kept = vec![left, mid];
    kept.sort_unstable();
    assert_eq!(sorted(&s, 0), kept);
    assert!(!s.app.tabs[1].root.contains(pin));
}

/// [`two_pins`] with a pane in each pin's band: `(window, m, r, by_m, by_r)`, `m` the
/// outer pin, on the right, and `r` the inner one, along the bottom.
fn two_shared() -> (TestApp, PaneId, PaneId, PaneId, PaneId) {
    let (mut s, left, m, r) = two_pins();
    s.act(Action::FocusPane(left));
    let by_m = split(&mut s, Axis::Vertical);
    s.act(Action::FocusPane(left));
    let by_r = split(&mut s, Axis::Horizontal);
    s.frames(SETTLE);
    drag_onto(&mut s, by_m, m, Direction::Down);
    drag_onto(&mut s, by_r, r, Direction::Right);
    assert_eq!(s.app.sticky.ids(), vec![m, r]);
    everywhere_the_same(&s);
    (s, m, r, by_m, by_r)
}

/// Whether `a` is under `b`, as wide.
fn under(s: &TestApp, a: PaneId, b: PaneId) -> bool {
    let (a, b) = (rect_in(s, 0, a), rect_in(s, 0, b));
    a.top() > b.bottom() && (a.left() - b.left()).abs() < 1.0 && (a.width() - b.width()).abs() < 1.0
}

/// Whether `a` is right of `b`, as tall.
fn right_of(s: &TestApp, a: PaneId, b: PaneId) -> bool {
    let (a, b) = (rect_in(s, 0, a), rect_in(s, 0, b));
    a.left() > b.right() && (a.top() - b.top()).abs() < 1.0 && (a.height() - b.height()).abs() < 1.0
}

#[test]
fn two_pins_can_each_have_company() {
    let (s, m, r, by_m, by_r) = two_shared();
    assert!(under(&s, by_m, m), "{}", shape(&s));
    assert!(right_of(&s, by_r, r), "{}", shape(&s));
    assert_eq!(outside(&s, 0).len(), 1);
}

#[test]
fn closing_or_unpinning_the_outer_pin_leaves_the_inner_ones_company() {
    for close_it in [true, false] {
        let (mut s, m, r, by_m, by_r) = two_shared();
        s.act(if close_it { Action::ClosePane(m) } else { Action::ToggleSticky(m) });
        s.frames(SETTLE);
        assert_eq!(s.app.sticky.ids(), vec![r]);
        assert!(shared(&s, 0) && right_of(&s, by_r, r), "closed {close_it}: {}", shape(&s));
        assert!(s.app.tabs[0].root.contains(by_m));
        everywhere_the_same(&s);
    }
}

#[test]
fn splitting_a_pin_with_company_puts_the_new_pane_outside_the_band() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let (mut s, left, mid, pin) = sharing();
        let band = the_band(&s);
        s.act(Action::FocusPane(pin));
        let new = split(&mut s, axis);
        s.frames(SETTLE);
        let out = outside(&s, 0);
        assert!(out.contains(&new) && out.contains(&left) && !out.contains(&mid), "{axis:?}: {out:?}");
        assert!(shared(&s, 0));
        assert_eq!(the_band(&s), band);
    }
}

#[test]
fn splitting_the_pin_where_everything_is_in_its_band_gives_the_band_its_thickness_back() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
        second_tab(&mut s);
        let band = the_band(&s);
        s.act(Action::MovePane(left, pin, Direction::Down));
        assert!(outside(&s, 0).is_empty());
        s.act(Action::FocusPane(pin));
        let new = split(&mut s, axis);
        s.frames(SETTLE);
        assert_eq!(outside(&s, 0), vec![new], "{axis:?}");
        assert!(shared(&s, 0));
        assert_eq!(the_band(&s), band, "{axis:?}");
    }
}

#[test]
fn on_a_phone_a_pane_dropped_beside_a_top_pin_shares_its_band() {
    let (mut s, left, pin) = pinned(phone(), PHONE);
    s.act(Action::MovePane(pin, left, Direction::Up));
    s.act(Action::FocusPane(left));
    let mid = split(&mut s, Axis::Vertical);
    second_tab(&mut s);
    let (whole, band) = (rect_in(&s, 1, pin), the_band(&s));
    drag_onto(&mut s, mid, pin, Direction::Right);
    assert!(shared(&s, 0));
    assert_eq!(the_band(&s), band);
    assert!(right_of(&s, mid, pin), "{}", shape(&s));
    assert_eq!(rect_in(&s, 1, pin), whole);
    assert!((whole.width() - s.app.frame.content_area.width()).abs() < 1.0, "{whole:?}");
}
