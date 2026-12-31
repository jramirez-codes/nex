//! A window with panes sharing a pinned pane's band, saved and opened again.

use crate::app::tests::input::pins::*;

/// Every tab's rects, in layout order: ids change on a restart.
fn rects(s: &TestApp) -> Vec<Vec<Rect>> {
    s.app.tabs.all().map(|t| laid_out(s, &t.root).into_iter().map(|(_, r)| r).collect()).collect()
}

/// Each pin's side and share, outermost first.
fn places(s: &TestApp) -> Vec<(Direction, f32)> {
    s.app.sticky.ids().into_iter().map(|id| s.app.sticky.place(id).unwrap()).collect()
}

/// `s` opened again looks as it did; returns the new window.
fn same_after_restart(s: &TestApp) -> TestApp {
    checked(s, reopened(s))
}

/// `after`, opened from what `s` saved, looks as `s` did.
fn checked(s: &TestApp, after: TestApp) -> TestApp {
    let (old, new) = (rects(s), rects(&after));
    assert_eq!(old.iter().map(Vec::len).collect::<Vec<_>>(), new.iter().map(Vec::len).collect::<Vec<_>>(), "{old:?} {new:?}");
    for (a, b) in old.iter().flatten().zip(new.iter().flatten()) {
        assert!((a.min - b.min).length() < 1.5 && (a.max - b.max).length() < 1.5, "{old:?}\n{new:?}");
    }
    let (old, new) = (places(s), places(&after));
    assert_eq!(old.len(), new.len());
    for (a, b) in old.iter().zip(&new) {
        assert!(a.0 == b.0 && (a.1 - b.1).abs() < 0.002, "{old:?} {new:?}");
    }
    everywhere_the_same(&after);
    after
}

/// Split `from` and drop the new pane on the `edge` of `pin`, so they share its band.
fn company(s: &mut TestApp, from: PaneId, pin: PaneId, edge: Direction) -> PaneId {
    s.act(Action::FocusPane(from));
    let new = split(s, Axis::Horizontal);
    s.act(Action::MovePane(new, pin, edge));
    assert!(s.app.sticky.shared(&s.app.tabs[0].root), "nothing shares the band");
    new
}

#[test]
fn a_shared_band_comes_back_with_the_pins_place_whichever_tab_is_shown() {
    let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
    company(&mut s, left, pin, Direction::Down);
    // The pin's band is the second half of the tab's first split.
    s.app.set_split_ratio(&[true], 0.3);
    s.frames(2);
    let (p, window) = (rect_in(&s, 0, pin), s.app.frame.content_area);
    assert!(p.height() < window.height() * 0.4, "the in-band ratio didn't take: {p:?}");
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    same_after_restart(&s);
    s.act(Action::GotoTab(1));
    same_after_restart(&s);
}

#[test]
fn a_band_that_fills_the_only_tab_keeps_the_pins_side_and_share() {
    let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
    let (side, share) = places(&s)[0];
    assert_eq!(side, Direction::Right);
    let width = rect_in(&s, 0, pin).width();
    s.act(Action::MovePane(left, pin, Direction::Down));
    assert!(s.app.sticky.shared(&s.app.tabs[0].root));
    let mut after = same_after_restart(&s);
    after.act(Action::NewTab);
    let (now, kept) = places(&after)[0];
    assert!(now == Direction::Right && (kept - share).abs() < 0.002, "{now:?} {kept}, was {share}");
    let id = after.app.sticky.ids()[0];
    let r = rect_in(&after, 1, id);
    assert!((r.width() - width).abs() < 1.5 && (r.right() - after.app.frame.content_area.right()).abs() < 1.5, "{r:?}, was {width} wide");
}

#[test]
fn two_pins_with_company_come_back() {
    let (mut s, left, m, r) = two_pins();
    company(&mut s, left, m, Direction::Down);
    company(&mut s, left, r, Direction::Right);
    same_after_restart(&s);
}

#[test]
fn on_a_phone_a_pin_along_the_top_with_company_comes_back() {
    let (mut s, left, pin) = pinned(phone(), PHONE);
    s.act(Action::MovePane(pin, left, Direction::Up));
    company(&mut s, left, pin, Direction::Right);
    assert_eq!(places(&s)[0].0, Direction::Up);
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    // `reopened` opens a desktop window.
    let saved = Session::from_json(&s.app.snapshot_session().unwrap().to_json()).unwrap();
    let mut after = TestApp::restoring(phone(), Some(saved), PHONE);
    after.frames(5);
    checked(&s, after);
}

#[test]
fn with_no_shared_band_no_place_is_saved() {
    let (mut s, _, _) = pinned(quiet_shell(), DESKTOP);
    s.act(Action::NewTab);
    let json = s.app.snapshot_session().unwrap().to_json();
    assert!(json.contains("\"sticky\""));
    assert!(!json.contains("\"share\"") && !json.contains("\"side\""), "{json}");
}

#[test]
fn an_old_file_with_a_shared_band_opens_with_the_pin_on_its_side() {
    let pin = serde_json::json!({ "kind": "terminal", "cwd": "/", "sticky": true });
    let own = || serde_json::json!({ "kind": "terminal", "cwd": "/" });
    let band = serde_json::json!({ "axis": "vertical", "ratio": 0.5, "a": pin, "b": own() });
    let root = serde_json::json!({ "axis": "horizontal", "ratio": 0.6, "a": own(), "b": band });
    let s = restored(&serde_json::json!({ "version": 1, "tabs": [{ "root": root }] }).to_string());
    assert_eq!(places(&s)[0].0, Direction::Right);
    let rects = &rects(&s)[0];
    let (p, below) = (rects[1], rects[2]);
    assert!(below.top() >= p.bottom() && (below.left() - p.left()).abs() < 1.0 && (below.width() - p.width()).abs() < 1.0, "{rects:?}");
}

#[test]
fn where_old_tabs_disagree_the_others_are_laid_out_as_the_one_shown() {
    for (active, side) in [(0, Direction::Right), (1, Direction::Up)] {
        let s = disagreeing(active, None);
        assert_eq!(places(&s)[0].0, side);
        let pin = s.app.sticky.ids()[0];
        for t in s.app.tabs.all() {
            assert!(!s.app.sticky.shared(&t.root) && s.app.sticky.outside(&t.root).is_some(), "{side:?}: {}", shape(&s));
        }
        assert_eq!(rect_in(&s, 0, pin), rect_in(&s, 1, pin), "{side:?}");
        everywhere_the_same(&s);
    }
}

#[test]
fn a_pin_listed_twice_in_a_tab_is_there_once() {
    let pin = || serde_json::json!({ "kind": "terminal", "cwd": "/", "sticky": true });
    let own = serde_json::json!({ "kind": "terminal", "cwd": "/" });
    let twice = serde_json::json!({ "axis": "vertical", "ratio": 0.5, "a": pin(), "b": pin() });
    let root = serde_json::json!({ "axis": "horizontal", "ratio": 0.6, "a": own, "b": twice });
    let mut s = restored(&serde_json::json!({ "version": 1, "tabs": [{ "root": root }] }).to_string());
    let id = s.app.sticky.ids()[0];
    let listed = |s: &TestApp| s.app.tabs[0].root.iter().filter(|&p| p == id).count();
    assert_eq!(listed(&s), 1, "{}", shape(&s));
    s.act(Action::ClosePane(id));
    assert_eq!(listed(&s), 0);
}
