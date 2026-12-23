//! What a ball looks like: a soft glow, and over it the ball and its tail as one shape, which
//! follows the path round its elbow. One mesh, no part of it over another: it is translucent,
//! and pieces drawn over each other would show as bright spots, pieces apart as dots.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Color32, Mesh, Painter, Pos2, Shape, Vec2};

/// How far the glow reaches, in radii, and how strong it is at its middle.
const GLOW: f32 = 2.5;
const GLOW_STRENGTH: f32 = 0.35;
/// How strong the tail is where it leaves the ball.
const TAIL_STRENGTH: f32 = 0.75;
/// The steps round the front of the ball.
const ROUND: usize = 12;

/// A ball on its way along `path`.
pub(super) struct Comet<'a> {
    pub(super) path: &'a [Pos2],
    /// How far along it the ball's centre is, and the end of its tail.
    pub(super) head: f32,
    pub(super) tail: f32,
    pub(super) radius: f32,
    pub(super) color: Color32,
}

impl Comet<'_> {
    pub(super) fn paint(&self, p: &Painter) {
        p.add(self.glow());
        p.add(self.body(1.0 / p.pixels_per_point()));
    }

    fn glow(&self) -> Shape {
        let (centre, r) = (along(self.path, self.head), self.radius * GLOW);
        let mut m = Mesh::default();
        // Eased out in two rings, so it has no edge.
        for (at, strength) in [(0.0, 1.0), (0.5, 0.35), (1.0, 0.0)] {
            for i in 0..2 * ROUND {
                let to = Vec2::angled(TAU * i as f32 / (2 * ROUND) as f32);
                m.colored_vertex(centre + to * r * at, self.color.gamma_multiply(GLOW_STRENGTH * strength));
            }
        }
        let n = 2 * ROUND as u32;
        for ring in 0..2 {
            for i in 0..n {
                let (a, b) = (ring * n + i, ring * n + (i + 1) % n);
                m.add_triangle(a, b, a + n);
                m.add_triangle(b, b + n, a + n);
            }
        }
        Shape::mesh(m)
    }

    /// The ball and its tail, its edges faded over a pixel (`px` points wide).
    fn body(&self, px: f32) -> Shape {
        let r = self.radius;
        let length = (self.head - self.tail).max(r);
        let mut m = Mesh::default();
        // Slices across the path, from the ball's middle back: finer in the ball itself.
        let mut behind: Vec<f32> = (0..=ROUND).map(|i| r * (FRAC_PI_2 * i as f32 / ROUND as f32).sin()).collect();
        let steps = ((length - r) / (length / 64.0).max(1.0)).ceil();
        behind.extend((1..=steps as usize).map(|i| r + (length - r) * i as f32 / steps));
        for &d in &behind {
            let at = along(self.path, self.head - d);
            // The way it goes there, taken over a little of it so the slices turn smoothly.
            let ahead = (along(self.path, self.head - d + 0.75) - along(self.path, self.head - d - 0.75)).normalized();
            let ball = (r * r - d * d).max(0.0).sqrt();
            let taper = r * (1.0 - d / length);
            let faded = (1.0 - (d - r).max(0.0) / (length - r).max(1e-3)).clamp(0.0, 1.0);
            // The ball is solid; from its back edge on the tail fades.
            let solid = ((r - d) / (0.4 * r)).clamp(0.0, 1.0);
            let strength = egui::lerp(TAIL_STRENGTH * faded..=1.0, solid);
            self.slice(&mut m, at, ahead.rot90(), ball.max(taper), strength, px);
        }
        for i in 1..behind.len() as u32 {
            let (a, b) = (4 * (i - 1), 4 * i);
            for k in 0..3 {
                m.add_triangle(a + k, a + k + 1, b + k);
                m.add_triangle(a + k + 1, b + k + 1, b + k);
            }
        }
        // The front half, from one side of the first slice round to the other.
        let centre = along(self.path, self.head);
        let side = (along(self.path, self.head + 0.75) - along(self.path, self.head - 0.75)).normalized().rot90();
        let middle = m.vertices.len() as u32;
        m.colored_vertex(centre, self.color);
        let (inner, outer) = (r - px / 2.0, r + px / 2.0);
        let mut last = (1, 0);
        for i in 1..=ROUND {
            let next = if i == ROUND {
                (2, 3)
            } else {
                let turn = std::f32::consts::PI * i as f32 / ROUND as f32;
                let to = side * turn.cos() - side.rot90() * turn.sin();
                let n = m.vertices.len() as u32;
                m.colored_vertex(centre + to * inner, self.color);
                m.colored_vertex(centre + to * outer, Color32::TRANSPARENT);
                (n, n + 1)
            };
            m.add_triangle(middle, last.0, next.0);
            m.add_triangle(last.0, last.1, next.0);
            m.add_triangle(last.1, next.1, next.0);
            last = next;
        }
        // The first slice's own middle is the front's too.
        m.add_triangle(1, 2, middle);
        Shape::mesh(m)
    }

    /// Four corners across the shape at `at`: faded out, solid, solid, faded out.
    fn slice(&self, m: &mut Mesh, at: Pos2, side: Vec2, half: f32, strength: f32, px: f32) {
        // Thinner than a pixel, it's fainter instead.
        let color = self.color.gamma_multiply(strength * (2.0 * half / px).min(1.0));
        let (inner, outer) = ((half - px / 2.0).max(0.0), half + px / 2.0);
        m.colored_vertex(at + side * outer, Color32::TRANSPARENT);
        m.colored_vertex(at + side * inner, color);
        m.colored_vertex(at - side * inner, color);
        m.colored_vertex(at - side * outer, Color32::TRANSPARENT);
    }
}

pub(super) fn length(path: &[Pos2]) -> f32 {
    path.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The point `distance` along `path` (which isn't empty), straight on past its ends.
pub(super) fn along(path: &[Pos2], mut distance: f32) -> Pos2 {
    let last = path.len().saturating_sub(2);
    for (i, w) in path.windows(2).enumerate() {
        let step = w[0].distance(w[1]);
        if (distance <= step || i == last) && step > 0.0 {
            return w[0] + (w[1] - w[0]) * (distance / step);
        }
        distance -= step;
    }
    path[0]
}
