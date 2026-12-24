//! The liquid blob that stands for the badge of an agent whose pipeline run works: a drop in
//! the badge's color on its dark disc, whose edge ripples and whose highlight rides along.

use std::f64::consts::TAU;

use egui::{Color32, Mesh, Painter, Pos2, Shape, Vec2};

use super::BADGE_RING;
use super::BADGE_RING_W;
use super::glyph;
use crate::agents::view::paint::colors::badge_color;
use crate::agents::view::rows::Badge;
use crate::agents::view::state::blobs::Liquid;
use crate::ui::theme::white_alpha;

/// How many points make up the blob's outline.
pub(in crate::agents::view) const POINTS: usize = 24;

/// How far off the radius (of it) the outline gets at most when it's calmest, and how much
/// further when it's liveliest.
const SWING: f64 = 0.10;
const SWING_MORE: f64 = 0.15;
/// The waves round the outline, each `(weight, lobes, period, phase)`: its share of the swing,
/// how many bumps it has, the seconds it takes to turn (negative turns the other way) and
/// where it starts.
const WAVES: [(f64, f64, f64, f64); 3] = [(0.07, 2.0, 3.1, 0.0), (0.05, 3.0, -4.3, 1.3), (0.03, 5.0, 2.3, 4.0)];
/// The fast one that joins them with more than a few agents at work ([`Liquid::ripple`]).
const RIPPLE: (f64, f64, f64, f64) = (0.06, 7.0, -1.5, 2.2);
/// A glyph's size on a blob, of its size on a disc: small enough to stay on the blob where
/// its edge dips in.
const GLYPH: f32 = 0.65;

/// The blob's closed outline round `at`, where `l` has it: the livelier, the further it swings.
/// Never more than 25% off `r`.
pub(in crate::agents::view) fn outline(at: Pos2, r: f32, l: &Liquid) -> [Pos2; POINTS] {
    let ripple = (RIPPLE.0 * l.ripple, RIPPLE.1, RIPPLE.2, RIPPLE.3);
    let waves = || WAVES.iter().chain([&ripple]);
    let weights: f64 = waves().map(|w| w.0).sum();
    let swing = SWING + SWING_MORE * l.lively;
    std::array::from_fn(|i| {
        let a = TAU * i as f64 / POINTS as f64;
        let w: f64 = waves().map(|&(weight, lobes, period, phase)| weight * (lobes * a + TAU * l.turned / period + phase).sin()).sum();
        let d = f64::from(r) * (1.0 + swing * w / weights);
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

/// The badge of an agent whose run goes on, `size` across centred on `at`: the ring's
/// disc, inside it a blob in `kind`'s color where `l` has it, a small highlight up and to the
/// left, and the kind's glyph on top. The color is opaque: an idle agent's faint gray would
/// hide that the blob moves.
pub(super) fn blob(p: &Painter, at: Pos2, size: f32, kind: Badge, l: &Liquid) {
    p.circle_filled(at, size / 2.0, BADGE_RING);
    let r = size / 2.0 - BADGE_RING_W;
    fan(p, at, &outline(at, r, l), badge_color(kind).to_opaque());
    let shine = at + Vec2::new(-0.3, -0.35) * r;
    fan(p, shine, &outline(shine, 0.28 * r, l), white_alpha(120));
    glyph(p, at, GLYPH * r, kind);
}
