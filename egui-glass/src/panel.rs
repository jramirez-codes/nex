//! Pane glass without backdrop sampling, as a plain mesh: the drop shadow, then the squircle
//! body (tint, luminous lift and top highlight), the inner glow and the two-tone rim.
//!
//! The outline is the superellipse glass.frag's `sd_squircle` draws, and the light on the
//! rim follows the shader, so panes and glass look alike.

use std::f32::consts::FRAC_PI_2;

use egui::epaint::{Mesh, Shadow, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Rect, Shape, Vec2, pos2, vec2};

use crate::geometry::{self, Squircle};
use crate::material::Material;

/// Points per corner, less one.
const CORNER_SEGMENTS: usize = 10;

/// Bands across the height the highlight covers.
const HIGHLIGHT_BANDS: usize = 8;

/// The panel at `rect` with corners of `radius` points, at `ppp` pixels per point.
pub(crate) fn shape(rect: Rect, radius: f32, mat: &Material, ppp: f32) -> Shape {
    let opacity = mat.opacity.min(1.0);
    // Written so that a NaN size draws nothing too.
    let sized = rect.is_finite() && rect.width() > 0.0 && rect.height() > 0.0;
    if !(sized && opacity > 0.0) {
        return Shape::Noop;
    }
    let feather = 1.0 / ppp.max(0.1);
    let mut mesh = body(rect, radius, mat, feather);
    mesh.append(glow(rect, radius, mat));
    mesh.append(rim(rect, radius, mat, feather));
    let mesh = Shape::mesh(mesh);
    if mat.shadow <= 0.0 {
        return mesh;
    }
    let shadow = Shadow {
        offset: [0, mat.shadow_y.round() as i8],
        blur: mat.shadow_radius.round().clamp(0.0, 255.0) as u8,
        spread: 0,
        color: Color32::from_black_alpha(((mat.shadow * opacity).clamp(0.0, 1.0) * 255.0).round() as u8),
    };
    Shape::Vec(vec![shadow.as_shape(rect, radius.clamp(0.0, 255.0)).into(), mesh])
}

/// A point of the outline and its outward normal.
#[derive(Clone, Copy)]
struct Point {
    pos: Pos2,
    normal: Vec2,
}

/// The right half of the outline of `rect`, from the top to the bottom: the top right corner,
/// then the bottom right one. The straight edges join them.
fn right_side(rect: Rect, radius: f32, mat: &Material) -> Vec<Point> {
    let Squircle { half, radii, power } = geometry::squircle([rect.width(), rect.height()], radius, mat.corner_smoothing);
    // As the shader limits them.
    let r = vec2(radii[0].min(half[0]).max(0.001), radii[1].min(half[1]).max(0.001));
    let center = rect.center();
    let inner = vec2(half[0] - r.x, half[1] - r.y);
    // The corner at `angle` from the x axis, towards the top (`up` -1) or bottom (1).
    let corner = |angle: f32, up: f32| {
        let (sin, cos) = angle.sin_cos();
        // `cos` of a right angle can come out a hair below zero, which has no real power.
        let u = vec2(cos.max(0.0).powf(2.0 / power), sin.max(0.0).powf(2.0 / power));
        let gradient = vec2(u.x.powf(power - 1.0) / r.x, u.y.powf(power - 1.0) / r.y).normalized();
        Point { pos: center + vec2(inner.x + r.x * u.x, up * (inner.y + r.y * u.y)), normal: vec2(gradient.x, up * gradient.y) }
    };
    let angle = |i: usize| FRAC_PI_2 * i as f32 / CORNER_SEGMENTS as f32;
    let top = (0..=CORNER_SEGMENTS).rev().map(|i| corner(angle(i), -1.0));
    let bottom = (0..=CORNER_SEGMENTS).map(|i| corner(angle(i), 1.0));
    top.chain(bottom).collect()
}

/// Adds a point at height `y` to the side, unless it is outside it or already has one.
fn split(side: &mut Vec<Point>, y: f32) {
    let Some(i) = side.windows(2).position(|w| w[0].pos.y < y && y < w[1].pos.y) else { return };
    let (a, b) = (side[i], side[i + 1]);
    let t = (y - a.pos.y) / (b.pos.y - a.pos.y);
    let point = Point { pos: a.pos + (b.pos - a.pos) * t, normal: (a.normal + (b.normal - a.normal) * t).normalized() };
    side.insert(i + 1, point);
}

/// The closed outline: down the right side, then up its mirror image.
fn ring(rect: Rect, right: &[Point]) -> Vec<Point> {
    let mirror = |p: &Point| Point { pos: pos2(2.0 * rect.center().x - p.pos.x, p.pos.y), normal: vec2(-p.normal.x, p.normal.y) };
    right.iter().copied().chain(right.iter().rev().map(mirror)).collect()
}

/// White at `alpha`, premultiplied.
fn white(alpha: f32) -> [f32; 4] {
    [alpha.clamp(0.0, 1.0); 4]
}

/// `top` over `bottom`, both premultiplied.
fn over(top: [f32; 4], bottom: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| top[i] + bottom[i] * (1.0 - top[3]))
}

fn color(premultiplied: [f32; 4]) -> Color32 {
    let [r, g, b, a] = premultiplied.map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

fn vertex(mesh: &mut Mesh, pos: Pos2, color: Color32) {
    mesh.vertices.push(Vertex { pos, uv: WHITE_UV, color });
}

/// Joins two loops of `n` vertices each, starting at `a` and `b`, with triangles.
fn join(mesh: &mut Mesh, a: u32, b: u32, n: u32) {
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(a + i, a + j, b + i);
        mesh.add_triangle(b + i, a + j, b + j);
    }
}

/// A ring between the closed outlines `outer` and `inner`, point for point, each vertex
/// colored by its function of the outline's point.
fn band(outer: &[Point], inner: &[Point], outer_color: impl Fn(&Point) -> Color32, inner_color: impl Fn(&Point) -> Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for p in outer {
        vertex(&mut mesh, p.pos, outer_color(p));
    }
    for p in inner {
        vertex(&mut mesh, p.pos, inner_color(p));
    }
    let n = outer.len() as u32;
    join(&mut mesh, 0, n, n);
    mesh
}

/// The ring `feather` wide outside `outline`, from `color` to nothing.
fn feathered(outline: &[Point], feather: f32, color: impl Fn(&Point) -> Color32) -> Mesh {
    let outside: Vec<Point> = outline.iter().map(|p| Point { pos: p.pos + p.normal * feather, ..*p }).collect();
    band(&outside, outline, |_| Color32::TRANSPARENT, color)
}

/// The outline `by` points inside the outline of `rect`, point for point.
fn inset(rect: Rect, radius: f32, mat: &Material, by: f32) -> Vec<Point> {
    let inner = rect.shrink(by);
    ring(inner, &right_side(inner, (radius - by).max(0.0), mat))
}

/// `by` limited to half the smaller side.
fn limit(rect: Rect, by: f32) -> f32 {
    by.max(0.0).min(0.5 * rect.width().min(rect.height()))
}

/// The face, in horizontal bands so its color can follow the height, and its feather.
fn body(rect: Rect, radius: f32, mat: &Material, feather: f32) -> Mesh {
    let opacity = mat.opacity.clamp(0.0, 1.0);
    let base = over(white(mat.body), mat.tint.to_array().map(|c| f32::from(c) / 255.0));
    let reach = mat.highlight_height.clamp(0.0, 1.0);
    let shade = |p: &Point| {
        let t = (p.pos.y - rect.top()) / rect.height();
        let fade = (1.0 - t / reach.max(0.01)).max(0.0);
        color(over(white(mat.highlight * fade * fade), base).map(|c| c * opacity))
    };

    let mut right = right_side(rect, radius, mat);
    for i in 1..=HIGHLIGHT_BANDS {
        split(&mut right, rect.top() + rect.height() * reach * i as f32 / HIGHLIGHT_BANDS as f32);
    }
    let outline = ring(rect, &right);

    let mut mesh = Mesh::default();
    for p in &outline {
        vertex(&mut mesh, p.pos, shade(p));
    }
    // The ring holds the right side top down, then the left side bottom up.
    let last = outline.len() as u32 - 1;
    for i in 0..right.len() as u32 - 1 {
        mesh.add_triangle(i, i + 1, last - i);
        mesh.add_triangle(last - i, i + 1, last - i - 1);
    }
    mesh.append(feathered(&outline, feather, shade));
    mesh
}

/// White just inside the outline, fading out over about `depth` points.
fn glow(rect: Rect, radius: f32, mat: &Material) -> Mesh {
    let width = limit(rect, mat.depth);
    if mat.glow <= 0.0 || width <= 0.0 {
        return Mesh::default();
    }
    let edge = color(white(mat.glow.min(1.0) * 0.5).map(|c| c * mat.opacity.clamp(0.0, 1.0)));
    let outline = ring(rect, &right_side(rect, radius, mat));
    band(&outline, &inset(rect, radius, mat, width), |_| edge, |_| Color32::TRANSPARENT)
}

/// The bright edge, lit from the upper left, and its feather.
fn rim(rect: Rect, radius: f32, mat: &Material, feather: f32) -> Mesh {
    if mat.rim <= 0.0 {
        return Mesh::default();
    }
    let light = vec2(-0.45, -0.89).normalized();
    let rim_far = mat.rim_far.clamp(0.0, 1.0);
    let lit = |p: &Point| {
        let facing = p.normal.dot(light);
        let key = (facing.max(0.0).powf(1.6) + rim_far * (-facing).max(0.0).powf(1.2)).min(1.0);
        color(white(mat.rim * (0.34 + 0.66 * key)).map(|c| c * mat.opacity.clamp(0.0, 1.0)))
    };
    let outline = ring(rect, &right_side(rect, radius, mat));
    let mut mesh = band(&outline, &inset(rect, radius, mat, limit(rect, mat.rim_width.max(1.0))), lit, lit);
    mesh.append(feathered(&outline, feather, lit));
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEATHER: f32 = 0.5;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(20.0, 30.0), vec2(300.0, 200.0))
    }

    fn parts(shape: Shape) -> (Option<Shape>, Mesh) {
        let (shadow, mesh) = match shape {
            Shape::Vec(mut layers) => {
                assert_eq!(layers.len(), 2);
                let mesh = layers.pop();
                (layers.pop(), mesh.unwrap())
            }
            mesh => (None, mesh),
        };
        match mesh {
            Shape::Mesh(mesh) => (shadow, (*mesh).clone()),
            other => panic!("not a mesh: {other:?}"),
        }
    }

    /// The color of `mesh` at `at`, interpolated in the first triangle holding it.
    fn color_at(mesh: &Mesh, at: Pos2) -> [f32; 4] {
        for triangle in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[triangle[i] as usize]);
            let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
            let area = cross(b.pos - a.pos, c.pos - a.pos);
            if area.abs() < 1e-6 {
                continue;
            }
            let wb = cross(at - a.pos, c.pos - a.pos) / area;
            let wc = cross(b.pos - a.pos, at - a.pos) / area;
            let wa = 1.0 - wb - wc;
            if wa.min(wb).min(wc) >= -1e-4 {
                return std::array::from_fn(|i| {
                    wa * f32::from(a.color.to_array()[i]) + wb * f32::from(b.color.to_array()[i]) + wc * f32::from(c.color.to_array()[i])
                });
            }
        }
        panic!("{at:?} is outside the mesh");
    }

    /// The alpha of the rim's vertex furthest towards `dir`.
    fn rim_alpha(mesh: &Mesh, dir: Vec2) -> u8 {
        let along = |v: &&Vertex| (v.pos - rect().center()).dot(dir);
        let solid = mesh.vertices.iter().filter(|v| v.color.a() > 0);
        solid.max_by(|a, b| along(a).total_cmp(&along(b))).unwrap().color.a()
    }

    #[test]
    fn the_mesh_stays_within_the_feathered_rect() {
        for (mat, radius) in [(Material::PANEL, 16.0), (Material::CONTROL, 1000.0), (Material::SHEET, 0.0)] {
            let (shadow, mesh) = parts(shape(rect(), radius, &mat, 1.0 / FEATHER));
            assert!(mesh.is_valid());
            let bounds = rect().expand(FEATHER + 1e-3);
            assert!(mesh.vertices.iter().all(|v| bounds.contains(v.pos)));
            // The shadow reaches further, by its blur and offset.
            let reach = bounds.expand(mat.shadow_radius + mat.shadow_y.abs());
            assert!(reach.contains_rect(shadow.unwrap().visual_bounding_rect()));
        }
    }

    #[test]
    fn the_highlight_fades_down_the_body() {
        let mat = Material::PANEL;
        let mesh = body(rect(), 16.0, &mat, FEATHER);
        let at = |t: f32| color_at(&mesh, pos2(rect().center().x, rect().top() + t * rect().height()));
        let (top, middle, low) = (at(0.0), at(0.5), at(0.9));
        assert!(top[0] > middle[0] && top[1] > middle[1] && top[2] > middle[2], "{top:?} {middle:?}");
        for (a, b) in middle.into_iter().zip(low) {
            assert!((a - b).abs() < 0.01, "{middle:?} {low:?}");
        }
    }

    #[test]
    fn the_bands_leave_no_gaps() {
        for radius in [0.0, 16.0, 1000.0] {
            let mesh = body(rect(), radius, &Material::PANEL, FEATHER);
            for i in 1..40 {
                for j in 1..40 {
                    let at = rect().lerp_inside(vec2(i as f32 / 40.0, j as f32 / 40.0));
                    // Corners are cut off, so stay clear of them.
                    if radius == 0.0 || rect().shrink2(vec2(rect().height() * 0.5, 0.0)).contains(at) {
                        assert!(color_at(&mesh, at)[3] > 0.0);
                    }
                }
            }
        }
    }

    #[test]
    fn the_rim_is_dimmer_away_from_the_light() {
        let (top_left, bottom_right) = (vec2(-0.45, -0.89), vec2(0.45, 0.89));
        let two_tone = rim(rect(), 40.0, &Material { rim_far: 0.3, ..Material::PANEL }, FEATHER);
        assert!(rim_alpha(&two_tone, top_left) > rim_alpha(&two_tone, bottom_right));
        let even = rim(rect(), 40.0, &Material { rim_far: 1.0, ..Material::PANEL }, FEATHER);
        // The two pow curves differ a little between the outline's points.
        assert!(rim_alpha(&even, top_left).abs_diff(rim_alpha(&even, bottom_right)) <= 3);
    }

    #[test]
    fn the_glow_is_only_there_when_asked_for() {
        assert!(glow(rect(), 16.0, &Material::PANEL).is_empty());
        let mesh = glow(rect(), 16.0, &Material::CONTROL);
        assert!(mesh.is_valid() && !mesh.is_empty());
        assert!(mesh.vertices.iter().all(|v| rect().expand(1e-3).contains(v.pos)));
    }

    #[test]
    fn invisible_or_empty_draws_nothing() {
        let clear = Material { opacity: 0.0, ..Material::PANEL };
        assert_eq!(shape(rect(), 16.0, &clear, 2.0), Shape::Noop);
        for bad in [Rect::from_min_size(Pos2::ZERO, Vec2::ZERO), Rect::from_min_size(Pos2::ZERO, vec2(-10.0, 5.0)), Rect::NAN, Rect::NOTHING] {
            assert_eq!(shape(bad, 16.0, &Material::PANEL, 2.0), Shape::Noop);
        }
        // Tiny but real: no panic.
        let tiny = Rect::from_min_size(Pos2::ZERO, vec2(0.2, 0.1));
        assert!(parts(shape(tiny, 16.0, &Material::CONTROL, 1.0)).1.is_valid());
    }
}
