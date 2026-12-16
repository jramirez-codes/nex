//! The flat look, for when real glass can't draw: iOS (wgpu), tests, glass turned off, GLES 2
//! and shaders that fail to compile. A translucent fill, soft shadow, hairline rim and a
//! highlight along the top edge, as nex drew its pills before egui-glass.

use std::f32::consts::PI;

use egui::epaint::{PathShape, PathStroke, Shadow};
use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::material::Material;

/// The fill of untinted glass.
pub fn default_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(0x5a, 0x55, 0x5e, 150)
}

/// The default hairline rim.
pub fn default_rim() -> Color32 {
    Color32::from_white_alpha(34)
}

/// `c` faded by `alpha`; at 1 exactly `c`.
fn fade(c: Color32, alpha: f32) -> Color32 {
    if alpha >= 1.0 { c } else { c.gamma_multiply(alpha.max(0.0)) }
}

/// A raised glass pill (any rounded rectangle) filled with `fill`, every layer faded by
/// `alpha`: soft shadow, the fill, a lighter upper half, a hairline border and a bright
/// highlight along the top edge.
pub fn pill(rect: Rect, radius: u8, fill: Color32, alpha: f32) -> Shape {
    let r = rect;
    let shadow = Shadow { offset: [0, 1], blur: 6, spread: 0, color: fade(Color32::from_black_alpha(110), alpha) };
    let upper = Rect::from_min_max(r.min, Pos2::new(r.right(), r.center().y));
    let top = CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
    let inset = radius as f32;
    Shape::Vec(vec![
        shadow.as_shape(r, radius).into(),
        Shape::rect_filled(r, radius, fade(fill, alpha)),
        Shape::rect_filled(upper, top, fade(Color32::from_white_alpha(9), alpha)),
        Shape::rect_stroke(r, radius, Stroke::new(1.0_f32, fade(default_rim(), alpha)), StrokeKind::Inside),
        Shape::line_segment(
            [Pos2::new(r.left() + inset, r.top() + 1.0), Pos2::new(r.right() - inset, r.top() + 1.0)],
            Stroke::new(1.0_f32, fade(Color32::from_white_alpha(46), alpha)),
        ),
    ])
}

/// A round glass disc at `center`: shadow (`shadow` from 0 to 1 of the full drop shadow),
/// `fill`, a hairline `rim` and a bright arc over the top third, every layer faded by `alpha`.
pub fn circle(center: Pos2, radius: f32, fill: Color32, rim: Color32, shadow: f32, alpha: f32) -> Shape {
    let c = center;
    let r = Rect::from_center_size(c, Vec2::splat(radius * 2.0));
    let drop = Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha((120.0 * shadow * alpha) as u8) };
    let arc: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = PI * (1.25 + 0.5 * i as f32 / 24.0);
            c + Vec2::angled(a) * (radius - 1.5)
        })
        .collect();
    Shape::Vec(vec![
        drop.as_shape(r, radius.min(255.0) as u8).into(),
        Shape::circle_filled(c, radius, fill.gamma_multiply(alpha)),
        Shape::circle_stroke(c, radius - 0.5, Stroke::new(1.0_f32, rim.gamma_multiply(alpha))),
        Shape::Path(PathShape::line(arc, PathStroke::new(1.0, Color32::from_white_alpha((50.0 * alpha) as u8)))),
    ])
}

/// The fallback for `mat` at `rect` with corners of `radius`: a [`circle`] for a square whose
/// corners make it round, else a [`pill`]. The fill is the material's tint, or
/// [`default_fill`] for clear glass; the material's opacity fades it.
pub fn shapes(rect: Rect, radius: f32, mat: &Material) -> Shape {
    let fill = if mat.tint.a() == 0 { default_fill() } else { mat.tint };
    let round = (rect.width() - rect.height()).abs() < 0.5 && radius >= rect.width() * 0.5 - 0.5;
    if round {
        let shadow = if mat.shadow > 0.0 { 1.0 } else { 0.0 };
        circle(rect.center(), rect.width() * 0.5, fill, default_rim(), shadow, mat.opacity.clamp(0.0, 1.0))
    } else {
        pill(rect, radius.round().clamp(0.0, 255.0) as u8, fill, mat.opacity.clamp(0.0, 1.0))
    }
}
