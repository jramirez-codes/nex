//! The liquid blob that stands for a running pipeline's badge: a green drop on the badge's
//! dark disc whose edge ripples and whose highlight rides along.

use std::f64::consts::TAU;

use egui::{Color32, Mesh, Painter, Pos2, Shape, Vec2};

use super::BADGE_RING;
use super::BADGE_RING_W;
use crate::agents::view::paint::colors::badge_color;
use crate::agents::view::rows::Badge;
use crate::ui::theme::white_alpha;

/// How many points make up the blob's outline.
pub(in crate::agents::view) const POINTS: usize = 24;

/// The waves round the outline, each `(amp, lobes, period, phase)`: how far out it pushes (of
/// the radius), how many bumps it has, the seconds it takes to turn (negative turns the other
/// way) and where it starts.
const WAVES: [(f64, f64, f64, f64); 3] = [(0.07, 2.0, 3.1, 0.0), (0.05, 3.0, -4.3, 1.3), (0.03, 5.0, 2.3, 4.0)];

/// The blob's closed outline round `at` at `time` (seconds), never more than 15% off `r`.
pub(in crate::agents::view) fn outline(at: Pos2, r: f32, time: f64) -> [Pos2; POINTS] {
    std::array::from_fn(|i| {
        let a = TAU * i as f64 / POINTS as f64;
        let w: f64 = WAVES.iter().map(|&(amp, lobes, period, phase)| amp * (lobes * a + TAU * time / period + phase).sin()).sum();
        let d = f64::from(r) * (1.0 + w);
        at + Vec2::new((d * a.cos()) as f32, (d * a.sin()) as f32)
    })
}

/// Fills `points` in `color` as a fan round `centre`, its edge anti-aliased over a pixel.
fn fan(p: &Painter, centre: Pos2, points: &[Pos2], color: Color32) {
    let px = 1.0 / p.pixels_per_point();
    let mut m = Mesh::default();
    m.colored_vertex(centre, color);
    for &at in points {
        let out = (at - centre).normalized() * (px / 2.0);
        m.colored_vertex(at - out, color);
        m.colored_vertex(at + out, Color32::TRANSPARENT);
    }
    let n = points.len() as u32;
    for i in 0..n {
        // Each point's inner vertex, its outer one the next after it.
        let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % n));
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(a + 1, b + 1, b);
    }
    p.add(Shape::mesh(m));
}

/// A working pipeline's badge `size` across centred on `at`, at `time` (seconds): the ring's
/// disc, the green blob inside it and a small highlight up and to the left.
pub(super) fn blob(p: &Painter, at: Pos2, size: f32, time: f64) {
    p.circle_filled(at, size / 2.0, BADGE_RING);
    let r = size / 2.0 - BADGE_RING_W;
    fan(p, at, &outline(at, r, time), badge_color(Badge::Working));
    let shine = at + Vec2::new(-0.3, -0.35) * r;
    fan(p, shine, &outline(shine, 0.28 * r, time), white_alpha(120));
}
