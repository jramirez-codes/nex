//! The liquid blob badge: which rows have it (an agent's, while a run it started works), and how
//! it is drawn.

use super::*;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::{BADGE_RING, POINTS, RowLook, badge_at, badge_color, outline, row};
use crate::agents::view::rows::{Badge, Row, RowKind, Rows};
use crate::agents::view::tests::paint::{bare, circles, placed};
use egui::{Color32, Rect, Shape, Vec2};

fn built(agents: Vec<Agent>) -> Rows {
    Rows::new(&Agents::new(agents), &Library::new())
}

fn found(rows: &Rows, pane: u64) -> &Row {
    &rows.rows[rows.find(key(pane)).unwrap()]
}

/// A pipeline run that agent `parent` started.
fn run(pane: u64, parent: u64, status: Status) -> Agent {
    let mut a = pipeline(pane, status);
    a.team.parent = Some(key(parent));
    a
}

fn at_status(pane: u64, parent: u64, status: Status) -> Agent {
    Agent { status, ..agent(pane, Some(parent)) }
}

/// A sub-agent of `parent`.
fn sub_of(pane: u64, parent: u64, status: Status) -> Agent {
    let mut a = sub(pane, None, pane);
    a.team.parent = Some(key(parent));
    a.status = status;
    a
}

#[test]
fn a_leads_blob_counts_the_agents_at_work_in_its_run_and_its_own_sub_agents() {
    let mut agents = vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        at_status(4, 2, Status::Working),
        sub_of(5, 3, Status::Working),
        at_status(6, 2, Status::Idle),
    ];
    let rows = built(agents.clone());
    assert_eq!(found(&rows, 1).blob, Some(3));
    assert_eq!(found(&rows, 1).badge, Badge::Idle);
    for pane in 2..=6 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
    assert!(rows.breathes);

    agents.extend([sub_of(7, 1, Status::Working), sub_of(8, 1, Status::Idle)]);
    assert_eq!(found(&built(agents), 1).blob, Some(4));
}

#[test]
fn a_run_with_no_stage_yet_counts_none_and_two_runs_add_up() {
    let rows = built(vec![agent(1, None), run(2, 1, Status::Working)]);
    assert_eq!(found(&rows, 1).blob, Some(0));
    assert!(rows.breathes, "the blob alone moves");

    let rows = built(vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        run(4, 1, Status::Working),
        at_status(5, 4, Status::Working),
        at_status(6, 4, Status::Working),
    ]);
    assert_eq!(found(&rows, 1).blob, Some(3));
}

#[test]
fn a_run_working_only_through_a_member_still_counts() {
    let rows = built(vec![agent(1, None), run(2, 1, Status::Idle), at_status(3, 2, Status::NeedsYou), at_status(4, 2, Status::Working)]);
    assert_eq!(found(&rows, 1).blob, Some(1));
}

#[test]
fn no_run_at_work_is_no_blob() {
    for (status, stage) in [(Status::Done, Status::Done), (Status::Done, Status::Idle), (Status::Idle, Status::Idle)] {
        let rows = built(vec![agent(1, None), run(2, 1, status), at_status(3, 2, stage)]);
        assert_eq!(found(&rows, 1).blob, None, "{status:?} {stage:?}");
    }
    let mut worker = helper(2, "one", None, 2);
    worker.status = Status::Working;
    for member in [worker, sub_of(2, 1, Status::Working)] {
        let rows = built(vec![agent(1, None), member]);
        assert_eq!(found(&rows, 1).blob, None);
    }
}

#[test]
fn a_helpers_run_puts_the_blob_on_the_helper() {
    let rows = built(vec![agent(1, None), helper(2, "one", None, 2), run(3, 2, Status::Working), at_status(4, 3, Status::Working)]);
    assert_eq!(found(&rows, 2).blob, Some(1));
    assert_eq!(found(&rows, 1).blob, None);
}

#[test]
fn nothing_inside_a_pipeline_has_a_blob() {
    // Stage 3 of an agent's run started run 4.
    let rows = built(vec![
        agent(1, None),
        run(2, 1, Status::Working),
        at_status(3, 2, Status::Working),
        run(4, 3, Status::Working),
        at_status(5, 4, Status::Working),
    ]);
    assert!(found(&rows, 1).blob.is_some());
    for pane in 2..=5 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
    // The same under a run started from a shell.
    let rows =
        built(vec![pipeline(1, Status::Working), at_status(2, 1, Status::Working), run(3, 2, Status::Working), at_status(4, 3, Status::Working)]);
    for pane in 1..=4 {
        assert_eq!(found(&rows, pane).blob, None, "pane {pane}");
    }
}

/// The shapes `row` paints for `r` at `at` seconds, animated or not.
fn paint_at(r: &Row, placed: &Placed, m: &Metrics, at: f64, animate: bool) -> Vec<Shape> {
    let ctx = reveal_ctx();
    let theme = Theme::from_config(&crate::config::Config::default());
    let viewing = Viewing::default();
    let mut out = None;
    for time in [at, at + 0.1] {
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(time), ..Default::default() };
        out = Some(ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let f = Frame {
                    base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                    viewing: &viewing,
                    traffic: &Traffic::default(),
                    now: Instant::now(),
                    time,
                    pulse: time,
                    animate,
                };
                row(&f, ui.painter(), placed, r, m, &RowLook::default());
            });
        }));
    }
    out.unwrap().shapes.into_iter().map(|s| s.shape).collect()
}

/// `shapes` in drawing order, those in groups too.
fn flat(shapes: &[Shape]) -> Vec<&Shape> {
    shapes
        .iter()
        .flat_map(|s| match s {
            Shape::Vec(v) => flat(v),
            s => vec![s],
        })
        .collect()
}

fn inside(spot: Pos2, size: f32) -> Rect {
    Rect::from_center_size(spot, Vec2::splat(size))
}

/// The vertices (and their colors) of each mesh drawn within the badge `size` across centred on `spot`.
fn blobs(shapes: &[Shape], spot: Pos2, size: f32) -> Vec<Vec<(Pos2, Color32)>> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) if inside(spot, size).contains_rect(m.calc_bounds()) => Some(m.vertices.iter().map(|v| (v.pos, v.color)).collect()),
            _ => None,
        })
        .collect()
}

/// The circles centred on `spot`: radius and fill.
fn discs(shapes: &[Shape], spot: Pos2) -> Vec<(f32, Color32)> {
    let mut found = Vec::new();
    shapes.iter().for_each(|s| circles(s, &mut found));
    found.iter().filter(|c| (c.0 - spot).length() < 0.5).map(|c| (c.1, c.2)).collect()
}

/// An agent's row, with `active` agents at work under it.
fn blob_row(kind: RowKind, badge: Badge, active: usize) -> Row {
    Row { blob: Some(active), ..bare(agent(1, None), kind, badge) }
}

/// The most the outline is off its radius, as a share of it, with `active` agents at work.
fn swing(active: usize) -> f32 {
    0.10 + 0.15 * (active.clamp(1, 8) - 1) as f32 / 7.0
}

#[test]
fn the_outline_morphs_and_stays_inside_its_backing() {
    let at = Pos2::new(50.0, 50.0);
    assert_ne!(outline(at, 4.5, 1.0, 1), outline(at, 4.5, 1.8, 1));
    for size in [14.0_f32, 12.0] {
        let r = size / 2.0 - 2.5;
        for active in [0, 1, 4, 8, 50] {
            for step in 0..=600 {
                let time = f64::from(step) * 0.1;
                let points = outline(at, r, time, active);
                assert_eq!(points.len(), POINTS);
                for p in points {
                    let d = (p - at).length();
                    assert!((d - r).abs() <= swing(active) * r + 1e-3, "{size}, {active} at {time}: {d} is too far off {r}");
                    assert!(d <= size / 2.0 - 0.5, "{size}, {active} at {time}: {d} leaves the backing");
                }
                assert_eq!(outline(at, r, time, 50), outline(at, r, time, 8));
                assert_eq!(outline(at, r, time, 0), outline(at, r, time, 1));
            }
        }
    }
}

#[test]
fn more_agents_at_work_make_it_livelier() {
    let (at, r) = (Pos2::new(50.0, 50.0), 4.5_f32);
    // The furthest a point gets in a quarter of a second, and the furthest off `r`.
    let measure = |active| {
        let (mut moved, mut off) = (0.0_f32, 0.0_f32);
        for step in 0..=600 {
            let time = f64::from(step) * 0.1;
            let (now, then) = (outline(at, r, time, active), outline(at, r, time + 0.25, active));
            for (a, b) in now.iter().zip(then) {
                moved = moved.max((*a - b).length());
                off = off.max(((*a - at).length() - r).abs());
            }
        }
        (moved, off)
    };
    let (one, four, eight) = (measure(1), measure(4), measure(8));
    assert!(four.0 > one.0 && eight.0 > four.0, "speed: {one:?} {four:?} {eight:?}");
    assert!(four.1 > one.1 && eight.1 > four.1, "reach: {one:?} {four:?} {eight:?}");
}

#[test]
fn the_blob_takes_the_agents_color_and_moves() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0)] {
        for badge in [Badge::Idle, Badge::Working, Badge::Done, Badge::NeedsYou, Badge::InReview, Badge::Failed, Badge::Queued] {
            let r = blob_row(kind, badge, 2);
            let (first, later) = (paint_at(&r, &at, &m, 1.0, true), paint_at(&r, &at, &m, 1.8, true));
            let (a, b) = (blobs(&first, spot, size), blobs(&later, spot, size));
            assert_eq!(a.first().map(|v| v[0].1), Some(badge_color(badge)), "{kind:?} {badge:?}");
            assert_ne!(a, b, "{kind:?} {badge:?}: the blob is still");
            for (v, _) in a.iter().chain(&b).flatten() {
                assert!((*v - spot).length() <= size / 2.0, "{kind:?} {badge:?}: {v:?} leaves the backing at {spot:?}");
            }
            assert_eq!(discs(&first, spot), [(size / 2.0, BADGE_RING)], "{kind:?} {badge:?}");
        }
    }
}

#[test]
fn a_done_or_failed_blob_keeps_its_glyph_on_top() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (badge, has_glyph) in [(Badge::Done, true), (Badge::Failed, true), (Badge::Idle, false)] {
        let shapes = paint_at(&blob_row(RowKind::Agent, badge, 1), &at, &m, 1.0, true);
        let shapes = flat(&shapes);
        let within = |s: &Shape| inside(spot, 14.0).contains_rect(s.visual_bounding_rect());
        let mesh = shapes.iter().rposition(|s| matches!(s, Shape::Mesh(_)) && within(s)).expect("a blob");
        let lines: Vec<usize> =
            (0..shapes.len()).filter(|&i| matches!(shapes[i], Shape::LineSegment { .. } | Shape::Path(_)) && within(shapes[i])).collect();
        assert_eq!(!lines.is_empty(), has_glyph, "{badge:?}: {lines:?}");
        assert!(lines.iter().all(|&i| i > mesh), "{badge:?}: the glyph is under the blob");
    }
}

#[test]
fn a_working_pipelines_badge_is_the_plain_breathing_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Pipeline, 14.0), (RowKind::Sub, 12.0)] {
        let r = bare(pipeline(1, Status::Working), kind, Badge::Working);
        let fill = |time| {
            let shapes = paint_at(&r, &at, &m, time, true);
            assert!(blobs(&shapes, spot, size).is_empty(), "{kind:?}");
            let found = discs(&shapes, spot);
            found.iter().find(|c| (c.0 - (size / 2.0 - 2.5)).abs() < 0.01).map(|c| c.1).unwrap_or_else(|| panic!("{kind:?}: {found:?}"))
        };
        assert_ne!(fill(1.0), fill(1.8), "{kind:?}: it doesn't breathe");
    }
}

#[test]
fn a_working_agent_with_no_run_keeps_its_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Agent, 14.0), (RowKind::Sub, 12.0)] {
        let shapes = paint_at(&bare(agent(1, None), kind, Badge::Working), &at, &m, 1.0, true);
        assert!(blobs(&shapes, spot, size).is_empty(), "{kind:?}");
        let found = discs(&shapes, spot);
        assert!(found.iter().any(|c| (c.0 - (size / 2.0 - 2.5)).abs() < 0.01), "{kind:?}: {found:?}");
    }
}

#[test]
fn with_animations_off_the_blob_is_a_still_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for badge in [Badge::Working, Badge::Done] {
        let r = blob_row(RowKind::Agent, badge, 5);
        for time in [1.0, 1.8] {
            let shapes = paint_at(&r, &at, &m, time, false);
            assert!(blobs(&shapes, spot, 14.0).is_empty(), "{badge:?} at {time}");
            let found = discs(&shapes, spot);
            assert!(found.contains(&(14.0 / 2.0 - 2.5, badge_color(badge))), "{badge:?} at {time}: {found:?}");
        }
    }
}
