//! A pinned pane's side and size: one of each, the same in every tab, however the panes are
//! moved, sized, split and saved.

mod band;
mod beside;
mod random;
mod restart;
mod switch;

use egui::{Pos2, Rect, Vec2};

use crate::app::PANE_GAP;
use crate::app::actions::Action;
use crate::app::tests::{DESKTOP, PHONE, SETTLE, TempDir, TestApp, quiet_shell};
use crate::app::workspace::layout::Node;
use crate::config::{Config, TabBar};
use crate::pane::{Axis, Direction, PaneId, PaneKind};
use crate::session::Session;

const SIDES: [Direction; 4] = [Direction::Left, Direction::Up, Direction::Down, Direction::Right];

fn window(cfg: Config, screen: Vec2) -> TestApp {
    let mut s = TestApp::new(cfg, screen);
    s.frames(3);
    s
}

fn desktop() -> TestApp {
    window(quiet_shell(), DESKTOP)
}

fn phone() -> Config {
    Config { tab_bar: TabBar::Sidebar, ..quiet_shell() }
}

fn focused(s: &TestApp) -> PaneId {
    s.app.focused_pane().unwrap()
}

/// Split the focused pane: the new one.
fn split(s: &mut TestApp, axis: Axis) -> PaneId {
    s.act(Action::Split(axis));
    focused(s)
}

/// A tab split in two with its right pane pinned: `(window, left, pin)`.
fn pinned(cfg: Config, screen: Vec2) -> (TestApp, PaneId, PaneId) {
    let mut s = window(cfg, screen);
    let left = focused(&s);
    let pin = split(&mut s, Axis::Horizontal);
    s.act(Action::ToggleSticky(pin));
    assert_eq!(s.app.sticky.ids(), vec![pin]);
    (s, left, pin)
}

/// A tab of three panes with two pinned, `m` on the right and `r` along the bottom, and a
/// second tab; the first is shown: `(window, left, m, r)`.
fn two_pins() -> (TestApp, PaneId, PaneId, PaneId) {
    let mut s = desktop();
    let left = focused(&s);
    let m = split(&mut s, Axis::Horizontal);
    let r = split(&mut s, Axis::Horizontal);
    s.act(Action::ToggleSticky(m));
    s.act(Action::ToggleSticky(r));
    s.act(Action::MovePane(r, left, Direction::Down));
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    (s, left, m, r)
}

fn laid_out(s: &TestApp, root: &Node) -> Vec<(PaneId, Rect)> {
    let mut rects = Vec::new();
    root.layout(s.app.frame.content_area, PANE_GAP, &mut rects, &mut Vec::new());
    rects
}

/// Where pane `id` is in terminal tab `tab`.
fn rect_in(s: &TestApp, tab: usize, id: PaneId) -> Rect {
    laid_out(s, &s.app.tabs[tab].root).into_iter().find(|&(p, _)| p == id).expect("not in the tab").1
}

/// The side of `space` that `pin` runs along the whole of, and what it leaves.
fn along(space: Rect, pin: Rect) -> Option<(Direction, Rect)> {
    let near = |a: f32, b: f32| (a - b).abs() < 1.0;
    let (mut left, full_w) = (space, near(pin.left(), space.left()) && near(pin.right(), space.right()));
    let full_h = near(pin.top(), space.top()) && near(pin.bottom(), space.bottom());
    let side = if full_w && near(pin.top(), space.top()) {
        left.min.y = pin.bottom() + PANE_GAP;
        Direction::Up
    } else if full_w && near(pin.bottom(), space.bottom()) {
        left.max.y = pin.top() - PANE_GAP;
        Direction::Down
    } else if full_h && near(pin.left(), space.left()) {
        left.min.x = pin.right() + PANE_GAP;
        Direction::Left
    } else if full_h && near(pin.right(), space.right()) {
        left.max.x = pin.left() - PANE_GAP;
        Direction::Right
    } else {
        return None;
    };
    Some((side, left))
}

/// The band of the pin at `pin`, along `side` of `space`: as thick as the pin, as long as `space`.
fn band(space: Rect, side: Direction, pin: Rect) -> Rect {
    let mut band = space;
    match side {
        Direction::Left => band.max.x = pin.right(),
        Direction::Right => band.min.x = pin.left(),
        Direction::Up => band.max.y = pin.bottom(),
        Direction::Down => band.min.y = pin.top(),
    }
    band
}

/// Every tab with panes outside the pins' bands gives each pin the same band, along a whole
/// side of what the bands outside it leave. The pin is as thick as its band, and as long
/// except where panes of the tab share it; every pane is in one band or outside them all.
/// Returns each pin's side and band, outermost first.
fn everywhere_the_same(s: &TestApp) -> Vec<(Direction, Rect)> {
    let pins = s.app.sticky.ids();
    let mut first: Option<Vec<(Direction, Rect)>> = None;
    for tab in s.app.tabs.all().filter(|t| s.app.sticky.outside(&t.root).is_some()) {
        let rects = laid_out(s, &tab.root);
        let mut space = s.app.frame.content_area;
        let got: Vec<(Direction, Rect)> = pins
            .iter()
            .map(|&id| {
                let r = rects.iter().find(|&&(p, _)| p == id).unwrap_or_else(|| panic!("pin {id} is missing from tab {}", tab.uid)).1;
                let band = band(space, s.app.sticky.place(id).unwrap().0, r);
                let (side, left) = along(space, band).unwrap_or_else(|| panic!("the band {band:?} of pin {id} isn't along a side of {space:?}"));
                let (company, others): (Vec<_>, Vec<_>) =
                    rects.iter().filter(|&&(p, _)| p != id).partition(|(_, r)| band.expand(1.0).contains_rect(*r));
                assert!(company.iter().all(|(p, _)| !pins.contains(p)), "two pins in the band of {id}");
                assert!(others.iter().all(|(_, r)| !band.shrink(1.0).intersects(*r)), "a pane is half in the band of {id}: {rects:?}");
                assert!(band.expand(1.0).contains_rect(r), "pin {id} at {r:?} sticks out of its band {band:?}");
                let (thick, long) = (across(side, r) - across(side, band), r.area() - band.area());
                assert!(thick.abs() < 1.0, "pin {id} at {r:?} doesn't reach across its band {band:?}");
                assert_eq!(long < -1000.0, !company.is_empty(), "pin {id} at {r:?} in its band {band:?} with {company:?}");
                space = left;
                (side, band)
            })
            .collect();
        match &first {
            None => first = Some(got),
            Some(first) => {
                for (a, b) in first.iter().zip(&got) {
                    let same = a.0 == b.0 && (a.1.min - b.1.min).length() < 0.5 && (a.1.max - b.1.max).length() < 0.5;
                    assert!(same, "tab {} has {got:?}, another {first:?}", tab.uid);
                }
            }
        }
    }
    first.unwrap_or_default()
}

fn assert_in_every_tab(s: &TestApp, id: PaneId) {
    assert!(s.app.tabs.all().all(|t| t.contains(id)), "pin {id} isn't in every tab");
}

fn moves_to_each_side_in_every_tab(cfg: fn() -> Config, screen: Vec2) {
    for home in [Action::ToggleExplorer, Action::ToggleAgentsTab] {
        let (mut s, left, pin) = pinned(cfg(), screen);
        s.act(Action::NewTab);
        s.act(home);
        assert!(s.app.tabs.home_shown());
        s.act(Action::GotoTab(0));
        for dir in SIDES {
            s.act(Action::MovePane(pin, left, dir));
            assert_eq!(everywhere_the_same(&s)[0].0, dir);
            assert_in_every_tab(&s, pin);
        }
        assert_eq!(s.app.tabs.all().count(), 3);
    }
}

#[test]
fn moving_a_pin_to_each_side_moves_it_in_every_tab() {
    moves_to_each_side_in_every_tab(quiet_shell, DESKTOP);
}

#[test]
fn on_a_phone_moving_a_pin_moves_it_in_every_tab() {
    moves_to_each_side_in_every_tab(phone, PHONE);
}

/// How big a pin along `side` is, across that side.
fn across(side: Direction, r: Rect) -> f32 {
    if matches!(side, Direction::Left | Direction::Right) { r.width() } else { r.height() }
}

fn sizes_in_every_tab(cfg: fn() -> Config, screen: Vec2) {
    for dir in SIDES {
        let (mut s, left, pin) = pinned(cfg(), screen);
        s.act(Action::MovePane(pin, left, dir));
        s.act(Action::NewTab);
        s.act(Action::GotoTab(0));
        s.frames(SETTLE);
        let (side, r) = everywhere_the_same(&s)[0];
        assert_eq!(side, dir);

        // The divider is the gap on the pin's inner side; drag it 40 points outwards.
        let half = PANE_GAP / 2.0;
        let (from, by) = match dir {
            Direction::Left => (Pos2::new(r.right() + half, r.center().y), Vec2::new(-40.0, 0.0)),
            Direction::Right => (Pos2::new(r.left() - half, r.center().y), Vec2::new(40.0, 0.0)),
            Direction::Up => (Pos2::new(r.center().x, r.bottom() + half), Vec2::new(0.0, -40.0)),
            Direction::Down => (Pos2::new(r.center().x, r.top() - half), Vec2::new(0.0, 40.0)),
        };
        s.drag(from, from + by, 5, 0);
        s.frames(SETTLE);
        let dragged = across(dir, everywhere_the_same(&s)[0].1);
        assert!((across(dir, r) - dragged - 40.0).abs() < 6.0, "{dir:?}: {} dragged to {dragged}", across(dir, r));

        // Both from the pin and from the pane beside it.
        for (focus, arrow) in [(pin, dir), (left, dir.opposite())] {
            let before = across(dir, everywhere_the_same(&s)[0].1);
            s.act(Action::FocusPane(focus));
            s.act(Action::ResizeSplit(arrow));
            let after = across(dir, everywhere_the_same(&s)[0].1);
            assert!((after - before).abs() > 10.0, "{dir:?}, {arrow:?}: {before} to {after}");
        }
    }
}

#[test]
fn a_divider_drag_and_the_resize_shortcut_size_it_in_every_tab() {
    sizes_in_every_tab(quiet_shell, DESKTOP);
}

#[test]
fn on_a_phone_sizing_a_pin_sizes_it_in_every_tab() {
    sizes_in_every_tab(phone, PHONE);
}

#[test]
fn dropped_on_an_edge_of_one_pane_of_four_it_takes_a_whole_side() {
    use Direction::{Down, Left, Up};
    // The pane of the 2x2 (top left, bottom left, top right, bottom right), the edge of it
    // dropped on, and the side that comes to.
    for (on, edge, side) in [(0, Up, Up), (0, Left, Left), (2, Up, Up), (3, Down, Down), (1, Up, Left)] {
        let (mut s, a, pin) = pinned(quiet_shell(), DESKTOP);
        s.act(Action::FocusPane(a));
        let c = split(&mut s, Axis::Horizontal);
        s.act(Action::FocusPane(a));
        let b = split(&mut s, Axis::Vertical);
        s.act(Action::FocusPane(c));
        let d = split(&mut s, Axis::Vertical);
        s.act(Action::NewTab);
        s.act(Action::GotoTab(0));
        s.frames(SETTLE);
        let r = s.card([a, b, c, d][on]);
        let at = match edge {
            Direction::Left => Pos2::new(r.left() + r.width() * 0.08, r.center().y),
            Direction::Right => Pos2::new(r.right() - r.width() * 0.08, r.center().y),
            Direction::Up => Pos2::new(r.center().x, r.top() + r.height() * 0.08),
            Direction::Down => Pos2::new(r.center().x, r.bottom() - r.height() * 0.08),
        };
        s.mouse_drag(s.header(pin), at);
        assert_eq!(everywhere_the_same(&s)[0].0, side, "dropped on the {edge:?} of pane {on}");
        assert_in_every_tab(&s, pin);
    }
}

#[test]
fn splitting_it_puts_the_new_pane_with_the_tabs_own() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let (mut s, _, pin) = pinned(quiet_shell(), DESKTOP);
        s.act(Action::NewTab);
        s.act(Action::GotoTab(0));
        let was = rect_in(&s, 0, pin);
        s.act(Action::SplitPane(pin, axis));
        let new = focused(&s);
        assert!(new != pin && !s.app.sticky.contains(new) && s.app.tabs[0].contains(new));
        assert!(!s.app.tabs[1].contains(new));
        assert_eq!(rect_in(&s, 0, pin), was);
        everywhere_the_same(&s);
    }
}

#[test]
fn splitting_it_in_a_tab_that_holds_only_it_gives_it_back_its_place() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let mut s = desktop();
        let pin = focused(&s);
        s.act(Action::ToggleSticky(pin));
        s.act(Action::NewTab);
        s.act(Action::GotoTab(0));
        let was = rect_in(&s, 1, pin);
        assert_eq!(rect_in(&s, 0, pin), s.app.frame.content_area, "it fills the tab with nothing else");
        s.act(Action::SplitPane(pin, axis));
        let new = focused(&s);
        assert!(new != pin && !s.app.sticky.contains(new) && s.app.tabs[0].contains(new));
        assert_eq!(rect_in(&s, 0, pin), was);
        everywhere_the_same(&s);
    }
}

#[test]
fn two_pins_keep_their_order_in_every_tab() {
    let (mut s, _, m, r) = two_pins();
    s.act(Action::NewTab);
    assert_eq!(s.app.sticky.ids(), vec![m, r]);
    assert_eq!(s.app.tabs.len(), 3);
    let at = everywhere_the_same(&s);
    assert_eq!((at[0].0, at[1].0), (Direction::Right, Direction::Down));
    assert_in_every_tab(&s, m);
    assert_in_every_tab(&s, r);
}

#[test]
fn sizing_one_pin_leaves_the_other_its_side_and_size() {
    let (mut s, _, m, r) = two_pins();
    let before = everywhere_the_same(&s);
    s.act(Action::FocusPane(r));
    s.act(Action::ResizeSplit(Direction::Up));
    let sized = everywhere_the_same(&s);
    assert!(sized[1].1.height() > before[1].1.height() + 10.0, "{before:?} {sized:?}");
    assert_eq!(sized[0], before[0]);
    s.act(Action::FocusPane(m));
    s.act(Action::ResizeSplit(Direction::Left));
    let after = everywhere_the_same(&s);
    assert!(after[0].1.width() > sized[0].1.width() + 10.0, "{sized:?} {after:?}");
    assert_eq!((after[1].0, after[1].1.height()), (Direction::Down, sized[1].1.height()));
}

#[test]
fn unpinning_or_closing_one_leaves_the_other_its_side() {
    for close in [false, true] {
        for first in [true, false] {
            let (mut s, _, m, r) = two_pins();
            let (gone, kept, side) = if first { (m, r, Direction::Down) } else { (r, m, Direction::Right) };
            s.act(if close { Action::ClosePane(gone) } else { Action::ToggleSticky(gone) });
            assert_eq!(s.app.sticky.ids(), vec![kept]);
            assert_eq!(everywhere_the_same(&s)[0].0, side);
            assert_in_every_tab(&s, kept);
        }
    }
}

#[test]
fn equalize_evens_the_tabs_own_panes_and_leaves_the_pin() {
    let (mut s, a, pin) = pinned(quiet_shell(), DESKTOP);
    s.act(Action::FocusPane(a));
    let c = split(&mut s, Axis::Horizontal);
    s.act(Action::FocusPane(a));
    let b = split(&mut s, Axis::Vertical);
    s.act(Action::FocusPane(c));
    let d = split(&mut s, Axis::Vertical);
    s.act(Action::ResizeSplit(Direction::Down));
    s.act(Action::ResizeSplit(Direction::Right));
    let was = rect_in(&s, 0, pin);
    s.act(Action::Equalize);
    let sizes: Vec<Vec2> = [a, b, c, d].iter().map(|&id| rect_in(&s, 0, id).size()).collect();
    for size in &sizes {
        assert!((size.x - sizes[0].x).abs() <= 2.0 && (size.y - sizes[0].y).abs() <= 2.0, "{sizes:?}");
    }
    assert_eq!(rect_in(&s, 0, pin), was);
}

#[test]
fn switching_tabs_neither_moves_nor_resizes_the_pinned_terminal() {
    let (mut s, _, pin) = pinned(quiet_shell(), DESKTOP);
    s.act(Action::NewTab);
    s.act(Action::Split(Axis::Vertical));
    let own = focused(&s);
    s.act(Action::GotoTab(0));
    s.frames(SETTLE);
    let seen = |s: &TestApp| {
        let size = s.app.panes.terminal(pin).unwrap().size();
        (size.cols, size.lines, s.card(pin))
    };
    let before = seen(&s);
    s.app.pending.push(Action::GotoTab(1));
    s.frame(Vec::new());
    assert!(s.app.frame.card_rects.iter().any(|&(id, _)| id == own), "the other tab is drawn");
    assert_eq!(seen(&s), before, "on the first frame");
    s.frames(SETTLE);
    assert_eq!(seen(&s), before, "settled");
}

/// A session of two tabs that disagree on the pinned pane's side and size (and, with
/// `files`, a Files tab that disagrees with both), opened.
fn disagreeing(active: usize, files: Option<&TempDir>) -> TestApp {
    let pin = || serde_json::json!({ "kind": "terminal", "cwd": "/", "sticky": true });
    let own = || serde_json::json!({ "kind": "terminal", "cwd": "/" });
    let mut json = serde_json::json!({ "version": 1, "active": active, "tabs": [
        { "root": { "axis": "horizontal", "ratio": 0.6, "a": own(), "b": pin() } },
        { "root": { "axis": "vertical", "ratio": 0.3, "a": pin(), "b": own() } },
    ] });
    if let Some(dir) = files {
        let listing = serde_json::json!({ "kind": "explorer", "cwd": dir.path() });
        json["explorer"] = serde_json::json!({ "root": { "axis": "horizontal", "ratio": 0.25, "a": pin(), "b": listing } });
        json["explorer_active"] = true.into();
    }
    restored(&json.to_string())
}

fn restored(json: &str) -> TestApp {
    let mut s = TestApp::restoring(quiet_shell(), Some(Session::from_json(json).unwrap()), DESKTOP);
    s.frames(5);
    s
}

/// The one pin's side, and how much of the window it takes across it.
fn place(s: &TestApp) -> (Direction, f32) {
    let at = everywhere_the_same(s);
    let [(side, r)] = at[..] else { panic!("one pin, not {at:?}") };
    (side, across(side, r) / across(side, s.app.frame.content_area))
}

#[test]
fn where_saved_tabs_disagree_the_one_shown_wins() {
    let files = TempDir::new("pins-files");
    for (active, files, side, share) in [(0, None, Direction::Right, 0.4), (1, None, Direction::Up, 0.3), (0, Some(&files), Direction::Left, 0.25)] {
        let s = disagreeing(active, files);
        assert_eq!(s.app.tabs.home_shown(), files.is_some());
        let got = place(&s);
        assert!(got.0 == side && (got.1 - share).abs() < 0.02, "active {active}: {got:?}, not {side:?} {share}");
        // In every tab, one with nothing beside the pin's band too.
        let (pin, band) = (s.app.sticky.ids()[0], everywhere_the_same(&s)[0].1);
        for t in s.app.tabs.all() {
            let r = laid_out(&s, &t.root).into_iter().find(|&(p, _)| p == pin).unwrap().1;
            assert_eq!(r, band, "active {active}, tab {}", t.uid);
        }
    }
}

#[test]
fn a_saved_pin_among_other_panes_goes_to_its_nearest_whole_side() {
    let pin = serde_json::json!({ "kind": "terminal", "cwd": "/", "sticky": true });
    let own = serde_json::json!({ "kind": "terminal", "cwd": "/" });
    let row = |a: &serde_json::Value, b: &serde_json::Value| serde_json::json!({ "axis": "horizontal", "ratio": 0.5, "a": a, "b": b });
    for (root, side) in [(row(&own, &row(&pin, &own)), Direction::Right), (row(&row(&own, &pin), &own), Direction::Left)] {
        let s = restored(&serde_json::json!({ "version": 1, "active": 0, "tabs": [{ "root": root }] }).to_string());
        let got = place(&s);
        assert!(got.0 == side && (got.1 - 0.25).abs() < 0.02, "{got:?}, not {side:?}");
    }
}

/// What `s` saves, through its file's text, opened in a fresh window.
fn reopened(s: &TestApp) -> TestApp {
    restored(&s.app.snapshot_session().unwrap().to_json())
}

#[test]
fn a_restart_keeps_the_pins_order_sides_and_sizes() {
    let (mut s, _, _, r) = two_pins();
    s.act(Action::FocusPane(r));
    s.act(Action::ResizeSplit(Direction::Up));
    let before = everywhere_the_same(&s);
    let after = everywhere_the_same(&reopened(&s));
    assert_eq!(after.len(), 2);
    for (a, b) in before.iter().zip(&after) {
        assert!(a.0 == b.0 && (a.1.min - b.1.min).length() <= 1.0 && (a.1.max - b.1.max).length() <= 1.0, "{before:?} {after:?}");
    }
}

/// Every tab's rects and focus, the tab shown and the pins.
fn shape(s: &TestApp) -> String {
    let tabs: Vec<_> = s.app.tabs.all().map(|t| (t.uid, t.focused, laid_out(s, &t.root))).collect();
    format!("{tabs:?} shown {:?} pins {:?}", s.app.tabs.shown_tab(), s.app.sticky.ids())
}

#[test]
fn moves_that_cant_be_made_change_nothing() {
    let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    let before = shape(&s);
    let gone = 9999;
    for (pane, target) in [(pin, pin), (left, left), (pin, gone), (gone, pin), (left, gone), (gone, left)] {
        for dir in SIDES {
            s.act(Action::MovePane(pane, target, dir));
            assert_eq!(shape(&s), before, "{pane} to the {dir:?} of {target}");
        }
    }
    // The tab's only own pane is beside the pin already, unless it goes above or below it.
    for dir in [Direction::Left, Direction::Right] {
        s.act(Action::MovePane(left, pin, dir));
        assert_eq!(shape(&s), before, "the only own pane to the {dir:?} of the pin");
    }
}
