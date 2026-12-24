//! A running pipeline's liquid blob badge: its outline, and which rows draw it.

use super::*;
use crate::agents::view::layout::{Metrics, Placed};
use crate::agents::view::paint::{BADGE_RING, POINTS, RowLook, badge_at, badge_color, outline, row};
use crate::agents::view::rows::{Badge, Row, RowKind};
use crate::agents::view::tests::paint::{bare, circles, placed};
use egui::{Color32, Rect, Shape, Vec2};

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

/// The vertices of each mesh drawn within the badge `size` across centred on `spot`.
fn blobs(shapes: &[Shape], spot: Pos2, size: f32) -> Vec<Vec<Pos2>> {
    fn walk(s: &Shape, inside: Rect, out: &mut Vec<Vec<Pos2>>) {
        match s {
            Shape::Mesh(m) if inside.contains_rect(m.calc_bounds()) => out.push(m.vertices.iter().map(|v| v.pos).collect()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, inside, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(s, Rect::from_center_size(spot, Vec2::splat(size)), &mut out));
    out
}

/// The circles centred on `spot`: radius and fill.
fn discs(shapes: &[Shape], spot: Pos2) -> Vec<(f32, Color32)> {
    let mut found = Vec::new();
    shapes.iter().for_each(|s| circles(s, &mut found));
    found.iter().filter(|c| (c.0 - spot).length() < 0.5).map(|c| (c.1, c.2)).collect()
}

#[test]
fn the_outline_morphs_and_stays_inside_its_backing() {
    let at = Pos2::new(50.0, 50.0);
    assert_ne!(outline(at, 4.5, 1.0), outline(at, 4.5, 1.8));
    for size in [14.0_f32, 12.0] {
        let r = size / 2.0 - 2.5;
        for step in 0..=600 {
            let time = f64::from(step) * 0.1;
            let points = outline(at, r, time);
            assert_eq!(points.len(), POINTS);
            for p in points {
                let d = (p - at).length();
                assert!((d - r).abs() <= 0.15 * r + 1e-3, "{size} at {time}: {d} is too far off {r}");
                assert!(d <= size / 2.0 - 0.5, "{size} at {time}: {d} leaves the backing");
            }
        }
    }
}

#[test]
fn a_working_pipelines_badge_is_a_blob_that_moves() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for (kind, size) in [(RowKind::Pipeline, 14.0), (RowKind::Sub, 12.0)] {
        let r = bare(pipeline(1, Status::Working), kind, Badge::Working);
        let (first, later) = (paint_at(&r, &at, &m, 1.0, true), paint_at(&r, &at, &m, 1.8, true));
        let (a, b) = (blobs(&first, spot, size), blobs(&later, spot, size));
        assert!(!a.is_empty() && !b.is_empty(), "{kind:?}: no blob");
        assert_ne!(a, b, "{kind:?}: the blob is still");
        for v in a.iter().chain(&b).flatten() {
            assert!((*v - spot).length() <= size / 2.0, "{kind:?}: {v:?} leaves the backing at {spot:?}");
        }
        for shapes in [&first, &later] {
            assert_eq!(discs(shapes, spot), [(size / 2.0, BADGE_RING)], "{kind:?}");
        }
    }
}

#[test]
fn a_working_agent_that_is_no_pipeline_keeps_its_disc() {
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
fn other_badges_of_a_pipeline_are_no_blob() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    for kind in [Badge::NeedsYou, Badge::InReview, Badge::Done, Badge::Failed, Badge::Queued, Badge::Idle] {
        let shapes = paint_at(&bare(pipeline(1, Status::Working), RowKind::Pipeline, kind), &at, &m, 1.0, true);
        assert!(blobs(&shapes, spot, 14.0).is_empty(), "{kind:?}");
    }
}

#[test]
fn with_animations_off_the_blob_is_a_still_disc() {
    let m = Metrics::WIDE;
    let at = placed(&m, 400.0, m.agent_h);
    let spot = badge_at(at.avatar);
    let r = bare(pipeline(1, Status::Working), RowKind::Pipeline, Badge::Working);
    for time in [1.0, 1.8] {
        let shapes = paint_at(&r, &at, &m, time, false);
        assert!(blobs(&shapes, spot, 14.0).is_empty(), "at {time}");
        let found = discs(&shapes, spot);
        assert!(found.contains(&(14.0 / 2.0 - 2.5, badge_color(Badge::Working))), "at {time}: {found:?}");
    }
}
