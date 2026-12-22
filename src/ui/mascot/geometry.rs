//! The 2D geometry the dog is drawn with, which epaint has none of: affine maps, Bézier outlines,
//! and triangulating and clipping polygons.

use egui::{Pos2, Vec2};

/// Append a quadratic Bézier from the last point through control `c` to `to`.
pub(super) fn quad(v: &mut Vec<Pos2>, c: Pos2, to: Pos2) {
    const STEPS: usize = 8;
    let from = *v.last().expect("a curve starts from a point");
    for i in 1..=STEPS {
        let s = i as f32 / STEPS as f32;
        let a = from.to_vec2() * (1.0 - s) * (1.0 - s);
        let b = c.to_vec2() * 2.0 * s * (1.0 - s);
        let d = to.to_vec2() * s * s;
        v.push((a + b + d).to_pos2());
    }
}

pub(super) fn cross(o: Pos2, a: Pos2, b: Pos2) -> f32 {
    (a - o).x * (b - o).y - (a - o).y * (b - o).x
}

/// Triangles covering a simple polygon (ear clipping). epaint only fills convex paths, and the
/// head and blaze aren't.
pub(super) fn triangulate(pts: &[Pos2]) -> Vec<[u32; 3]> {
    let area: f32 = (0..pts.len()).map(|i| cross(Pos2::ZERO, pts[i], pts[(i + 1) % pts.len()])).sum();
    let ccw = area > 0.0;
    let mut left: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len().saturating_sub(2));
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (pts[left[(i + n - 1) % n]], pts[left[i]], pts[left[(i + 1) % n]]);
            let turn = cross(a, b, c);
            if (turn > 0.0) != ccw || turn.abs() < 1e-4 {
                return false;
            }
            // No other corner inside the ear.
            left.iter().all(|&j| {
                let q = pts[j];
                if q == a || q == b || q == c {
                    return true;
                }
                let (d1, d2, d3) = (cross(a, b, q), cross(b, c, q), cross(c, a, q));
                let inside = if ccw { d1 > 0.0 && d2 > 0.0 && d3 > 0.0 } else { d1 < 0.0 && d2 < 0.0 && d3 < 0.0 };
                !inside
            })
        });
        // A degenerate remainder (collinear points): drop a corner and carry on.
        let i = ear.unwrap_or(0);
        out.push([left[(i + n - 1) % n] as u32, left[i] as u32, left[(i + 1) % n] as u32]);
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0] as u32, left[1] as u32, left[2] as u32]);
    }
    out
}

/// The convex hull, counter-clockwise in math terms (monotone chain).
pub(super) fn convex_hull(pts: &[Pos2]) -> Vec<Pos2> {
    let mut v = pts.to_vec();
    v.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull: Vec<Pos2> = Vec::with_capacity(v.len() + 1);
    for pass in 0..2 {
        let start = hull.len();
        for &q in v.iter() {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0 {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
        if pass == 0 {
            v.reverse();
        }
    }
    hull
}

/// `subject` clipped to the convex polygon `clip` (Sutherland–Hodgman). The blaze is clipped
/// to the head's hull, which matches the head wherever the blaze reaches its edge.
pub(super) fn clip_convex(subject: &[Pos2], clip: &[Pos2]) -> Vec<Pos2> {
    let mut out = subject.to_vec();
    for i in 0..clip.len() {
        let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
        let input = std::mem::take(&mut out);
        let inside = |q: Pos2| cross(a, b, q) >= 0.0;
        for j in 0..input.len() {
            let (cur, prev) = (input[j], input[(j + input.len() - 1) % input.len()]);
            let cut = || {
                let (d1, d2) = (cross(a, b, prev), cross(a, b, cur));
                prev + (cur - prev) * (d1 / (d1 - d2))
            };
            match (inside(prev), inside(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cut()),
                (false, true) => {
                    out.push(cut());
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
    }
    out
}

/// A 2D affine map: `p ↦ (a·x + c·y + e, b·x + d·y + f)`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    /// SVG units around `from` to points around `to`, `scale` points per unit.
    pub(super) fn map(from: Pos2, to: Pos2, scale: f32) -> Self {
        Affine { a: scale, b: 0.0, c: 0.0, d: scale, e: to.x - from.x * scale, f: to.y - from.y * scale }
    }

    /// CSS `translate(t) rotate(deg) scale(s)` with `transform-origin: o`.
    pub(super) fn about(o: Pos2, t: Vec2, deg: f32, s: Vec2) -> Self {
        let (sin, cos) = deg.to_radians().sin_cos();
        let (a, b, c, d) = (cos * s.x, sin * s.x, -sin * s.y, cos * s.y);
        Affine { a, b, c, d, e: o.x + t.x - (a * o.x + c * o.y), f: o.y + t.y - (b * o.x + d * o.y) }
    }

    /// `self` after `inner` (`inner` is applied first).
    pub(super) fn then(&self, inner: &Affine) -> Self {
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    pub(super) fn inverse(&self) -> Self {
        let det = self.a * self.d - self.b * self.c;
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) }
    }

    pub(super) fn apply(&self, q: Pos2) -> Pos2 {
        Pos2::new(self.a * q.x + self.c * q.y + self.e, self.b * q.x + self.d * q.y + self.f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::mascot::close;

    #[test]
    fn transforms_compose_like_css() {
        let m = Affine::about(Pos2::new(10.0, 10.0), Vec2::new(1.0, 0.0), 90.0, Vec2::splat(2.0));
        let q = m.apply(Pos2::new(11.0, 10.0));
        assert!(close(q.x, 11.0) && close(q.y, 12.0));
        let back = m.inverse().apply(q);
        assert!(close(back.x, 11.0) && close(back.y, 10.0));
    }
}
