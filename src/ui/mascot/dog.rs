//! The nex collie from `assets/nex-animated.svg`, without its tile, painted with egui shapes
//! (nex has no SVG renderer). It marks the Files tab. [`paint`] takes the time since the
//! intro started: the dog pops in, opens its eyes, sniffs, looks left and right, blinks twice
//! and bleps, with the same keyframes as the SVG, then rests on the pose of `assets/nex.svg`.

use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::{Color32, Painter, Pos2, Rect, Shape, Vec2};

use crate::ui::mascot::geometry::{Affine, clip_convex, convex_hull, quad, triangulate};
use crate::ui::mascot::keyframes::Pose;
use crate::ui::motion::glide::Lerp;

pub use crate::ui::mascot::keyframes::{BLEP_START, INTRO};

/// The SVG area the dog covers (strokes included), as center and side, in viewBox units.
const CENTER: Pos2 = Pos2::new(64.0, 67.0);
const SIDE: f32 = 86.0;
const COAT_FROM: Pos2 = Pos2::new(26.0, 24.0);
const COAT_TO: Pos2 = Pos2::new(102.0, 108.0);
const COAT_A: Color32 = Color32::from_rgb(0xc7, 0x92, 0xea);
const COAT_B: Color32 = Color32::from_rgb(0x6c, 0xb6, 0xff);
const FOLD: Color32 = Color32::from_rgb(0x5b, 0x6f, 0xc4);
const BLAZE: Color32 = Color32::from_rgb(0xf4, 0xf1, 0xf7);
const INK: Color32 = Color32::from_rgb(0x16, 0x14, 0x1a);
const TONGUE: Color32 = Color32::from_rgb(0xff, 0x7a, 0xa2);
const TONGUE_LINE: Color32 = Color32::from_rgb(0xd9, 0x4f, 0x7c);
/// The coat's stroke in the SVG (round joins), which rounds every corner of the silhouette.
const COAT_STROKE: f32 = 5.0;

/// Paint the dog filling the square centered in `r`. `t` is seconds since the intro started
/// (anything past [`INTRO`] is the resting pose). `dim` blends every color toward a color,
/// by an amount, which keeps the dog opaque (so overlapping shapes don't show seams).
pub fn paint(p: &Painter, r: Rect, t: f32, dim: (Color32, f32)) {
    let scale = r.width().min(r.height()) / SIDE;
    let base = Affine::map(CENTER, r.center(), scale);
    let pose = Pose::at(t);
    let shade = Shade { inverse: base.inverse(), dim };
    let tilt = base.then(&Affine::about(Pos2::new(64.0, 100.0), Vec2::ZERO, pose.tilt, Vec2::splat(1.0)));
    let stroke = COAT_STROKE * scale;

    let layer = |opacity: f32| {
        let mut p = p.clone();
        p.multiply_opacity(opacity);
        p
    };

    // Left ear, pricked.
    let ear_l = tilt.then(&Affine::about(Pos2::new(46.0, 54.0), Vec2::ZERO, pose.ear_l_rot, Vec2::splat(pose.ear_l_scale)));
    let ear_l_p = layer(pose.ear_l_op);
    rounded(&ear_l_p, &ear_l, &[[35.0, 61.0], [31.0, 27.0], [56.0, 45.0]].map(pt), stroke * pose.ear_l_scale, Fill::Coat, shade);

    // The head, then the right ear above it so its folded tip overlaps the head.
    let head = tilt.then(&Affine::about(Pos2::new(64.0, 75.0), Vec2::ZERO, 0.0, Vec2::splat(pose.head_scale)));
    let head_p = layer(pose.head_op);
    let outline = head_outline();
    rounded(&head_p, &head, &outline, stroke * pose.head_scale, Fill::Coat, shade);

    let ear_r = tilt.then(&Affine::about(Pos2::new(83.0, 53.0), Vec2::ZERO, pose.ear_r_rot, Vec2::splat(pose.ear_r_scale)));
    let ear_r_p = layer(pose.ear_r_op);
    let ear_stroke = stroke * pose.ear_r_scale;
    rounded(&ear_r_p, &ear_r, &[[93.0, 61.0], [97.0, 37.0], [80.0, 31.0], [72.0, 45.0]].map(pt), ear_stroke, Fill::Coat, shade);
    rounded(&ear_r_p, &ear_r, &[[80.0, 31.0], [97.0, 37.0], [90.0, 51.0]].map(pt), ear_stroke, Fill::Solid(FOLD), shade);

    // Blaze and muzzle, clipped to the head.
    let blaze = clip_convex(&blaze_outline(), &convex_hull(&outline));
    let blaze_screen: Vec<Pos2> = blaze.iter().map(|&q| head.apply(q)).collect();
    fill(&head_p, &blaze_screen, &triangulate(&blaze), Fill::Solid(BLAZE), shade);
    // A hairline of the same white antialiases the mesh's edge.
    head_p.add(PathShape::closed_line(blaze_screen, PathStroke::new(0.8_f32, shade.solid(BLAZE))));

    // Eyes.
    let eyes = head.then(&Affine::about(Pos2::new(64.0, 67.0), Vec2::new(pose.eyes_x, 0.0), 0.0, Vec2::new(1.0, pose.eyes_sy)));
    let eye_r = 4.5 * scale * pose.head_scale;
    for x in [47.0, 81.0] {
        let c = eyes.apply(Pos2::new(x, 67.0));
        head_p.add(Shape::ellipse_filled(c, Vec2::new(eye_r, eye_r * pose.eyes_sy), shade.solid(INK)));
    }

    // Tongue, behind the nose.
    if pose.tongue_op > 0.0 {
        let tongue = head.then(&Affine::about(Pos2::new(64.0, 91.0), Vec2::ZERO, 0.0, Vec2::new(1.0, pose.tongue_sy)));
        let mut pts = vec![Pos2::new(60.5, 91.0)];
        quad(&mut pts, Pos2::new(60.0, 101.5), Pos2::new(64.0, 101.5));
        quad(&mut pts, Pos2::new(68.0, 101.5), Pos2::new(67.5, 91.0));
        let pts: Vec<Pos2> = pts.into_iter().map(|q| tongue.apply(q)).collect();
        let tongue_p = {
            let mut p = head_p.clone();
            p.multiply_opacity(pose.tongue_op);
            p
        };
        tongue_p.add(PathShape::convex_polygon(pts, shade.solid(TONGUE), PathStroke::NONE));
        let line = [tongue.apply(Pos2::new(64.0, 94.5)), tongue.apply(Pos2::new(64.0, 99.0))];
        tongue_p.line_segment(line, (1.0 * scale * pose.head_scale, shade.solid(TONGUE_LINE)));
    }

    // Nose.
    let nose = head.then(&Affine::about(Pos2::new(64.0, 87.0), pose.nose_t, 0.0, pose.nose_s));
    let mut pts = vec![Pos2::new(57.0, 84.0)];
    quad(&mut pts, Pos2::new(64.0, 80.5), Pos2::new(71.0, 84.0));
    quad(&mut pts, Pos2::new(71.0, 89.0), Pos2::new(64.0, 94.0));
    quad(&mut pts, Pos2::new(57.0, 89.0), Pos2::new(57.0, 84.0));
    pts.pop();
    rounded(&head_p, &nose, &pts, 2.0 * scale * pose.head_scale, Fill::Solid(INK), shade);
}

fn pt([x, y]: [f32; 2]) -> Pos2 {
    Pos2::new(x, y)
}

/// The head: `M45 46 Q64 38 83 46 L96 64 L103 78 L92 81 Q88 97 73 105 Q64 109 55 105 Q40 97
/// 36 81 L25 78 L32 64 Z`.
fn head_outline() -> Vec<Pos2> {
    let mut v = vec![Pos2::new(45.0, 46.0)];
    quad(&mut v, Pos2::new(64.0, 38.0), Pos2::new(83.0, 46.0));
    v.extend([[96.0, 64.0], [103.0, 78.0], [92.0, 81.0]].map(pt));
    quad(&mut v, Pos2::new(88.0, 97.0), Pos2::new(73.0, 105.0));
    quad(&mut v, Pos2::new(64.0, 109.0), Pos2::new(55.0, 105.0));
    quad(&mut v, Pos2::new(40.0, 97.0), Pos2::new(36.0, 81.0));
    v.extend([[25.0, 78.0], [32.0, 64.0]].map(pt));
    v
}

/// The blaze running down the face into the muzzle (before clipping to the head).
fn blaze_outline() -> Vec<Pos2> {
    let mut v = vec![Pos2::new(61.0, 36.0), Pos2::new(67.0, 36.0)];
    quad(&mut v, Pos2::new(69.0, 50.0), Pos2::new(69.5, 61.0));
    quad(&mut v, Pos2::new(70.0, 71.0), Pos2::new(80.0, 77.0));
    quad(&mut v, Pos2::new(91.0, 84.0), Pos2::new(88.0, 96.0));
    v.extend([[80.0, 113.0], [48.0, 113.0], [40.0, 96.0]].map(pt));
    quad(&mut v, Pos2::new(37.0, 84.0), Pos2::new(48.0, 77.0));
    quad(&mut v, Pos2::new(58.0, 71.0), Pos2::new(58.5, 61.0));
    quad(&mut v, Pos2::new(59.0, 50.0), Pos2::new(61.0, 36.0));
    v.pop(); // back at the start
    v
}

#[derive(Clone, Copy)]
enum Fill {
    Coat,
    Solid(Color32),
}

/// Turns SVG colors into painted ones: the coat gradient (in the dog's own space, so fill and
/// outline agree), and the dim.
#[derive(Clone, Copy)]
struct Shade {
    inverse: Affine,
    dim: (Color32, f32),
}

impl Shade {
    fn solid(&self, c: Color32) -> Color32 {
        Color32::lerp(c, self.dim.0, self.dim.1)
    }

    fn at(&self, fill: Fill, screen: Pos2) -> Color32 {
        match fill {
            Fill::Solid(c) => self.solid(c),
            Fill::Coat => {
                let q = self.inverse.apply(screen);
                let axis = COAT_TO - COAT_FROM;
                let s = ((q - COAT_FROM).dot(axis) / axis.length_sq()).clamp(0.0, 1.0);
                self.solid(Color32::lerp(COAT_A, COAT_B, s))
            }
        }
    }
}

/// A filled polygon with a round-joined outline of `width` (like SVG's `stroke-linejoin:
/// round`): a fill mesh, then each edge as a segment and a dot on every corner, so sharp
/// corners (the ear tips) round off instead of spiking into miters.
fn rounded(p: &Painter, m: &Affine, pts: &[Pos2], width: f32, color: Fill, shade: Shade) {
    let screen: Vec<Pos2> = pts.iter().map(|&q| m.apply(q)).collect();
    fill(p, &screen, &triangulate(pts), color, shade);
    if width <= 0.0 {
        return;
    }
    for (i, &a) in screen.iter().enumerate() {
        let b = screen[(i + 1) % screen.len()];
        let stroke = PathStroke::new_uv(width, move |_, at| shade.at(color, at));
        p.add(PathShape::line(vec![a, b], stroke));
        p.circle_filled(a, width / 2.0, shade.at(color, a));
    }
}

/// A mesh over `screen` from triangle `indices`, colored per vertex.
fn fill(p: &Painter, screen: &[Pos2], indices: &[[u32; 3]], color: Fill, shade: Shade) {
    let mut mesh = Mesh::default();
    for &q in screen {
        mesh.colored_vertex(q, shade.at(color, q));
    }
    for &[a, b, c] in indices {
        mesh.add_triangle(a, b, c);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::mascot::close;
    use crate::ui::mascot::geometry::cross;

    #[test]
    fn concave_outlines_triangulate_fully() {
        let area = |pts: &[Pos2], tris: &[[u32; 3]]| -> f32 {
            tris.iter().map(|t| cross(pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]).abs() / 2.0).sum()
        };
        let polygon_area =
            |pts: &[Pos2]| -> f32 { (0..pts.len()).map(|i| cross(Pos2::ZERO, pts[i], pts[(i + 1) % pts.len()])).sum::<f32>().abs() / 2.0 };
        let head = head_outline();
        assert!(close(area(&head, &triangulate(&head)) / polygon_area(&head), 1.0));
        let blaze = clip_convex(&blaze_outline(), &convex_hull(&head));
        assert!(close(area(&blaze, &triangulate(&blaze)) / polygon_area(&blaze), 1.0));
        // Clipping trims the blaze to the head: nothing above its brow or below its chin.
        assert!(blaze.iter().all(|q| q.y >= 41.9 && q.y <= 107.1));
    }
}
