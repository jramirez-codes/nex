//! Whole frames: a team's connectors moving with its rows as it opens and closes, each
//! elbow on its row's current centre and each line reaching its last child and no further.
//! `balls`: what runs along them.

mod balls;

use super::*;
use crate::agents::motion::MOVE;
use crate::agents::view::layout::Placed;
use crate::agents::view::paint::BRANCH_INK;
use crate::ui::icons::{branch_geometry, branch_stem};

/// The connector ink in a frame, on screen: its lines (thin rects) and its elbows (the
/// bounds of each curve and arm).
#[derive(Debug, Default)]
struct Ink {
    stems: Vec<Rect>,
    arms: Vec<Rect>,
}

/// Connector ink: [`BRANCH_INK`] at some opacity (its grey, premultiplied, scaled whole).
fn is_ink(c: egui::Color32) -> bool {
    let [r, g, b, a] = c.to_array();
    a > 0 && a <= BRANCH_INK.a() && r == g && g == b && b == a
}

fn ink(shapes: &[egui::epaint::ClippedShape]) -> Ink {
    fn walk(s: &egui::Shape, out: &mut Ink) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if is_ink(r.fill) && r.rect.width() < 3.0 && r.rect.height() > 0.0 => out.stems.push(r.rect),
            egui::Shape::Path(p) if matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if is_ink(c)) => {
                out.arms.push(Rect::from_points(&p.points))
            }
            _ => {}
        }
    }
    let mut out = Ink::default();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// What the pane needs to place a row on screen: its place in the layout, and the offset
/// from content to screen.
fn placed(pane: &AgentsPane, k: u64) -> Placed {
    let l = laid(pane);
    l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(k)).cloned().unwrap_or_else(|| panic!("a{k} laid out"))
}

/// Content to screen, from the team's top row (a stop that doesn't move).
fn offset(pane: &AgentsPane, top: u64) -> Vec2 {
    row_rect(pane, top).min - placed(pane, top).rect.min
}

/// Where the row of `k`'s avatar centre is drawn now, on screen (its laid-out place from
/// `at`, the layout that had it).
fn drawn_centre(pane: &AgentsPane, time: f64, k: u64, at: &Placed, off: Vec2) -> f32 {
    drawn_y(pane, time, k) + (at.avatar.center().y - at.rect.top()) + off.y
}

/// Frames after a toggle until the rows are `MOVE / 2` into their glide (the motion starts
/// on the first frame after the toggle).
fn half_way(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) -> Vec<egui::epaint::ClippedShape> {
    let start = *time + 0.05;
    let mut shapes = frame_wide(ctx, pane, agents, time, 800.0);
    while *time < start + MOVE / 2.0 - 1e-6 {
        shapes = frame_wide(ctx, pane, agents, time, 800.0);
    }
    shapes
}

/// A line to check: its parent and children, each with its place in the open team's
/// layout, and that layout's connector slots.
struct Line<'a> {
    parent: (u64, &'a Placed),
    children: &'a [(u64, Placed)],
    slots: &'a [(Rect, bool)],
}

/// Checks the line from `parent` down to `children` (laid out at `at`, in order) as drawn
/// at `time`: every elbow at its column sits on the current centre of one of the children;
/// the line reaches the last child's centre, if that is clear of the parent's avatar, and no
/// further (else nothing of it is drawn below the avatar); its pieces meet with no gap and
/// none drawn twice.
fn check_line(pane: &AgentsPane, time: f64, ink: &Ink, line: Line, off: Vec2, what: &str) {
    let Line { parent, children, slots } = line;
    let x = parent.1.avatar.center().x + off.x;
    let stems: Vec<Rect> = {
        let mut s: Vec<Rect> = ink.stems.iter().filter(|r| (r.center().x - x).abs() < 1.5).copied().collect();
        s.sort_by(|a, b| a.top().total_cmp(&b.top()));
        s
    };
    let arms: Vec<&Rect> = ink.arms.iter().filter(|r| (r.left() - x).abs() < 1.5).collect();
    let centres: Vec<f32> = children.iter().map(|(k, at)| drawn_centre(pane, time, *k, at, off)).collect();
    for a in &arms {
        assert!(centres.iter().any(|c| (a.bottom() - c).abs() < 1.0), "{what}: an elbow at {a:?} on no child's centre {centres:?}");
    }
    // Where the line leaves the parent as laid out (under its avatar), moved with it.
    let laid_start = slots
        .iter()
        .filter(|(r, _)| (r.left() - parent.1.avatar.center().x).abs() < 0.01 && r.top() >= parent.1.rect.top() && r.top() < parent.1.rect.bottom())
        .map(|(r, _)| r.top())
        .fold(parent.1.avatar.bottom(), f32::max);
    let start = laid_start + off.y + (drawn_y(pane, time, parent.0) - parent.1.rect.top());
    let last = *centres.last().expect("children");
    if last > start + 1.0 {
        assert!(arms.iter().any(|a| (a.bottom() - last).abs() < 1.0), "{what}: the last child's elbow at {last}: {arms:?}");
        let bottom = stems.iter().map(|r| r.bottom()).chain(arms.iter().map(|a| a.bottom())).fold(f32::MIN, f32::max);
        assert!((bottom - last).abs() < 1.0, "{what}: the line ends at the last child's centre {last}, not {bottom}");
    } else {
        assert!(stems.iter().all(|r| r.bottom() <= start + 1.0) && arms.is_empty(), "{what}: nothing below the avatar: {stems:?} {arms:?}");
    }
    for w in stems.windows(2) {
        assert!(w[1].top() <= w[0].bottom() + 0.6, "{what}: a gap between {:?} and {:?}", w[0], w[1]);
        assert!(w[1].top() >= w[0].bottom() - 0.01, "{what}: {:?} and {:?} overlap", w[0], w[1]);
    }
}

/// Nothing of the connectors is above the team's top row as it is drawn.
fn check_under_top(pane: &AgentsPane, time: f64, ink: &Ink, top: u64, off: Vec2, what: &str) {
    let y = drawn_y(pane, time, top) + off.y;
    for r in ink.stems.iter().chain(&ink.arms) {
        assert!(r.top() >= y - 0.01, "{what}: {r:?} above the top row at {y}");
    }
}

/// An agent with three helpers, and an agent below it.
fn team() -> Agents {
    Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), helper(4, "lint", None, 4), agent(9, None)])
}

/// The team's rows as laid out open.
fn open_rows(pane: &AgentsPane) -> (Placed, Vec<(u64, Placed)>) {
    (placed(pane, 1), [2, 3, 4].map(|k| (k, placed(pane, k))).to_vec())
}

#[test]
fn opening_half_way_each_elbow_is_on_its_row_and_the_line_reaches_the_last_child() {
    let ctx = context(true);
    let list = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &list, &mut time);
    pane.toggle_team(key(1));
    let shapes = half_way(&ctx, &mut pane, &list, &mut time);
    let (top, members) = open_rows(&pane);
    let slots = laid(&pane).layout.slots.clone();
    let off = offset(&pane, 1);
    let m = drawn_y(&pane, time, 4);
    assert!(m > top.rect.top() && m < members[2].1.rect.top(), "half way out: {m}");
    let ink = ink(&shapes);
    assert!(!ink.arms.is_empty(), "elbows show half way: {ink:?}");
    check_line(&pane, time, &ink, Line { parent: (1, &top), children: &members, slots: &slots }, off, "opening");
    check_under_top(&pane, time, &ink, 1, off, "opening");
}

#[test]
fn closing_half_way_the_line_shortens_with_the_rows() {
    let ctx = context(true);
    let list = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let (top, members) = open_rows(&pane);
    let slots = laid(&pane).layout.slots.clone();
    let off = offset(&pane, 1);
    let at_rest = ink(&frame_wide(&ctx, &mut pane, &list, &mut time, 800.0));
    let rest_bottom = at_rest.stems.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
    pane.toggle_team(key(1));
    let shapes = half_way(&ctx, &mut pane, &list, &mut time);
    let ink = ink(&shapes);
    // The closing rows are drawn from the layout that last had them.
    check_line(&pane, time, &ink, Line { parent: (1, &top), children: &members, slots: &slots }, off, "closing");
    check_under_top(&pane, time, &ink, 1, off, "closing");
    let bottom = ink.stems.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
    assert!(bottom < rest_bottom - 10.0, "the line shortens: {bottom} vs {rest_bottom} at rest");
}

#[test]
fn a_team_opened_again_before_it_has_closed_keeps_its_line_joined() {
    let ctx = context(true);
    let list = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let (top, members) = open_rows(&pane);
    let slots = laid(&pane).layout.slots.clone();
    let off = offset(&pane, 1);
    pane.toggle_team(key(1));
    for _ in 0..3 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 800.0);
    }
    pane.toggle_team(key(1));
    for _ in 0..3 {
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 800.0);
        let ink = ink(&shapes);
        check_line(&pane, time, &ink, Line { parent: (1, &top), children: &members, slots: &slots }, off, "opened again");
        check_under_top(&pane, time, &ink, 1, off, "opened again");
    }
    settle(&ctx, &mut pane, &list, &mut time);
    let ink = ink(&frame_wide(&ctx, &mut pane, &list, &mut time, 800.0));
    check_line(&pane, time, &ink, Line { parent: (1, &top), children: &members, slots: &slots }, off, "settled");
}

/// The connectors as shipped, at rest: each slot of the layout drawn by `icons`' own
/// geometry on the pixel grid, in [`BRANCH_INK`], nothing else.
fn at_rest(pane: &AgentsPane, ctx: &egui::Context, ink: &Ink, top: u64) {
    let l = laid(pane);
    let off = offset(pane, top);
    let ppp = ctx.pixels_per_point();
    let mut stems = Vec::new();
    let mut arms = Vec::new();
    for &(r, last) in &l.layout.slots {
        let r = r.translate(off);
        if r.width() <= 0.0 {
            stems.push(branch_stem(r.left(), r.top(), r.bottom(), ppp));
        } else {
            let g = branch_geometry(r, last, ppp);
            stems.push(g.stem);
            arms.push(Rect::from_points(&g.elbow));
        }
    }
    let sorted = |mut v: Vec<Rect>| {
        v.retain(|r| r.height() > 0.0 || r.width() >= 3.0);
        v.sort_by(|a, b| a.left().total_cmp(&b.left()).then(a.top().total_cmp(&b.top())));
        v
    };
    let near = |a: &[Rect], b: &[Rect]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x.min - y.min).length() < 1e-3 && (x.max - y.max).length() < 1e-3)
    };
    let (want_stems, got_stems) = (sorted(stems), sorted(ink.stems.clone()));
    assert!(near(&got_stems, &want_stems), "the lines as shipped:\n got {got_stems:?}\nwant {want_stems:?}");
    let (want_arms, got_arms) = (sorted(arms), sorted(ink.arms.clone()));
    assert!(near(&got_arms, &want_arms), "the elbows as shipped:\n got {got_arms:?}\nwant {want_arms:?}");
}

#[test]
fn with_animations_off_a_team_opens_with_its_connectors_as_shipped_at_once() {
    let ctx = context(false);
    let list = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &list, &mut time);
    pane.toggle_team(key(1));
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 800.0);
    let ink = ink(&shapes);
    assert!(!ink.stems.is_empty());
    at_rest(&pane, &ctx, &ink, 1);
    pane.toggle_team(key(1));
    let ink = self::ink(&frame_wide(&ctx, &mut pane, &list, &mut time, 800.0));
    assert!(ink.stems.is_empty() && ink.arms.is_empty(), "closed at once: {ink:?}");
}

#[test]
fn at_rest_the_connectors_are_drawn_as_shipped() {
    let ctx = context(true);
    let list = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let ink = ink(&frame_wide(&ctx, &mut pane, &list, &mut time, 800.0));
    at_rest(&pane, &ctx, &ink, 1);
    for r in &ink.stems {
        assert!(r.width() > 0.0, "a whole pixel column: {r:?}");
    }
}

/// An agent with a helper and a run it started, the run with a stage: the helper on the
/// agent's line, the stage on the run's.
fn nested() -> Agents {
    let mut run = pipeline(2, Status::Idle);
    run.team.parent = Some(key(1));
    run.team.started = 2;
    let mut stage = agent(3, Some(2));
    stage.session = Some("build".into());
    let mut other = agent(5, Some(2));
    other.session = Some("test".into());
    let spawned = helper(4, "demo-helper", Some("demo-helper"), 4);
    Agents::new(vec![agent(1, None), run, stage, other, spawned])
}

#[test]
fn nested_levels_move_with_their_rows_opening_and_closing() {
    let ctx = context(true);
    let list = nested();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let off = offset(&pane, 1);
    let (agent_row, run_row) = (placed(&pane, 1), placed(&pane, 2));
    let helper_row = vec![(4, placed(&pane, 4))];
    let stages = vec![(3, placed(&pane, 3)), (5, placed(&pane, 5))];
    let slots = laid(&pane).layout.slots.clone();
    let rest = ink(&frame_wide(&ctx, &mut pane, &list, &mut time, 800.0));
    at_rest(&pane, &ctx, &rest, 1);
    for (what, toggles) in [("closing", 1), ("opening", 1)] {
        for _ in 0..toggles {
            pane.toggle_team(key(1));
        }
        let shapes = half_way(&ctx, &mut pane, &list, &mut time);
        let ink = ink(&shapes);
        check_line(
            &pane,
            time,
            &ink,
            Line { parent: (1, &agent_row), children: &helper_row, slots: &slots },
            off,
            &format!("{what}: the agent's line"),
        );
        check_line(&pane, time, &ink, Line { parent: (2, &run_row), children: &stages, slots: &slots }, off, &format!("{what}: the run's line"));
        check_under_top(&pane, time, &ink, 1, off, what);
        settle(&ctx, &mut pane, &list, &mut time);
    }
}

/// A helper joining an open team slides out from under its top row: the elbows already
/// there stay drawn on their rows the whole time, the line reaching the lowest one drawn.
#[test]
fn a_member_joining_an_open_team_leaves_the_tree_drawn() {
    let ctx = context(true);
    let before = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &before, &mut time);
    let off = offset(&pane, 1);
    let members = [2, 3].map(|k| (k, placed(&pane, k)));
    let after = team();
    for n in 0..6 {
        let ink = ink(&frame_wide(&ctx, &mut pane, &after, &mut time, 800.0));
        let centres: Vec<f32> = members.iter().map(|(k, at)| drawn_centre(&pane, time, *k, at, off)).collect();
        for c in &centres {
            assert!(ink.arms.iter().any(|a| (a.bottom() - c).abs() < 1.0), "frame {n}: an elbow at {c}: {:?}", ink.arms);
        }
        let x = placed(&pane, 1).avatar.center().x + off.x;
        let bottom = ink.stems.iter().filter(|r| (r.center().x - x).abs() < 1.5).map(|r| r.bottom()).fold(f32::MIN, f32::max);
        let lowest = ink.arms.iter().map(|a| a.bottom()).fold(f32::MIN, f32::max);
        assert!(bottom <= lowest + 1.0, "frame {n}: no line past the lowest arm {lowest}: {bottom}");
        let mut stems: Vec<&Rect> = ink.stems.iter().filter(|r| (r.center().x - x).abs() < 1.5).collect();
        stems.sort_by(|a, b| a.top().total_cmp(&b.top()));
        for w in stems.windows(2) {
            assert!((w[1].top() - w[0].bottom()).abs() < 0.01, "frame {n}: the line breaks between {:?} and {:?}", w[0], w[1]);
        }
    }
}

/// A helper moved from one open team to another: the team it left has no connectors
/// any more, and none are drawn on it while its old ones would be fading.
#[test]
fn a_team_left_with_no_connectors_draws_none_while_its_old_ones_go() {
    let ctx = context(true);
    let mut moved = helper(2, "build", None, 2);
    let mut other = agent(3, Some(9));
    other.session = Some("other".into());
    let before = Agents::new(vec![agent(1, None), moved.clone(), agent(9, None), other.clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    pane.toggle_team(key(9));
    settle(&ctx, &mut pane, &before, &mut time);
    let top = placed(&pane, 1);
    moved.team.parent = Some(key(9));
    let after = Agents::new(vec![agent(1, None), agent(9, None), moved, other]);
    for n in 0..3 {
        let ink = ink(&frame_wide(&ctx, &mut pane, &after, &mut time, 800.0));
        let off = Vec2::new(row_rect(&pane, 1).min.x - top.rect.min.x, drawn_y(&pane, time, 1) - top.rect.top() + offset(&pane, 1).y);
        let row = top.rect.translate(off);
        let on_it: Vec<&Rect> = ink.stems.iter().chain(&ink.arms).filter(|r| r.intersects(row.shrink2(Vec2::new(0.0, 1.0)))).collect();
        assert!(on_it.is_empty(), "frame {n}: connectors left on a1's card at {row:?}: {on_it:?}");
    }
}

/// An agent that exits while its helpers stay: its old connectors aren't drawn over the
/// helpers left behind.
#[test]
fn an_agent_leaving_its_helpers_behind_takes_its_connectors_with_it() {
    let ctx = context(true);
    let before = team();
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &before, &mut time);
    assert!(!ink(&frame_wide(&ctx, &mut pane, &before, &mut time, 800.0)).stems.is_empty());
    let after = Agents::new(vec![helper(2, "build", None, 2), helper(3, "test", None, 3), helper(4, "lint", None, 4), agent(9, None)]);
    for n in 0..4 {
        let ink = ink(&frame_wide(&ctx, &mut pane, &after, &mut time, 800.0));
        assert!(pane.view.motion.rows.get(&key(1)).is_none_or(|r| r.leaving), "a1 is going");
        let new = laid(&pane).layout.slots.len();
        if new == 0 {
            assert!(ink.stems.is_empty() && ink.arms.is_empty(), "frame {n}: stale connectors drawn: {ink:?}");
        }
    }
}
