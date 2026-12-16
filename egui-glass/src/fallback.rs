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
/// [`default_fill`] for clear glass; the material's opacity fades it. Edge-only glass lies
/// over content, so it is only the hairline rim.
pub fn shapes(rect: Rect, radius: f32, mat: &Material) -> Shape {
    if mat.edge_only {
        let stroke = Stroke::new(1.0_f32, fade(default_rim(), mat.opacity.clamp(0.0, 1.0)));
        return Shape::rect_stroke(rect, radius.round().clamp(0.0, 255.0) as u8, stroke, StrokeKind::Inside);
    }
    let fill = if mat.tint.a() == 0 { default_fill() } else { mat.tint };
    let round = (rect.width() - rect.height()).abs() < 0.5 && radius >= rect.width() * 0.5 - 0.5;
    if round {
        let shadow = if mat.shadow > 0.0 { 1.0 } else { 0.0 };
        circle(rect.center(), rect.width() * 0.5, fill, default_rim(), shadow, mat.opacity.clamp(0.0, 1.0))
    } else {
        pill(rect, radius.round().clamp(0.0, 255.0) as u8, fill, mat.opacity.clamp(0.0, 1.0))
    }
}

/// Flat pane glass for [`panel`](crate::panel) with glass turned off: the shadow, `mat`'s
/// tint as the fill and a hairline rim, faded by `mat.opacity`.
pub fn panel(rect: Rect, radius: f32, mat: &Material) -> Shape {
    let alpha = mat.opacity.clamp(0.0, 1.0);
    let r = radius.round().clamp(0.0, 255.0) as u8;
    let mut shapes = Vec::new();
    if mat.shadow > 0.0 {
        let color = fade(Color32::from_black_alpha((mat.shadow.clamp(0.0, 1.0) * 255.0) as u8), alpha);
        let shadow = Shadow { offset: [0, mat.shadow_y.round() as i8], blur: mat.shadow_radius.round().clamp(0.0, 255.0) as u8, spread: 0, color };
        shapes.push(shadow.as_shape(rect, r).into());
    }
    shapes.push(Shape::rect_filled(rect, r, fade(mat.tint, alpha)));
    shapes.push(Shape::rect_stroke(rect, r, Stroke::new(1.0_f32, fade(default_rim(), alpha)), StrokeKind::Inside));
    Shape::Vec(shapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers(shape: Shape) -> Vec<Shape> {
        match shape {
            Shape::Vec(layers) => layers,
            other => panic!("not layered: {other:?}"),
        }
    }

    fn fill(shape: &Shape) -> Color32 {
        match shape {
            Shape::Rect(r) => r.fill,
            Shape::Circle(c) => c.fill,
            other => panic!("not filled: {other:?}"),
        }
    }

    /// The color a layer of a pill shows.
    fn color(shape: &Shape) -> Color32 {
        match shape {
            Shape::Rect(r) if r.stroke.width > 0.0 => r.stroke.color,
            Shape::LineSegment { stroke, .. } => stroke.color,
            other => fill(other),
        }
    }

    fn sized(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(w, h))
    }

    #[test]
    fn a_round_square_is_a_circle() {
        let layers = layers(shapes(sized(40.0, 40.0), 20.0, &Material::CLEAR));
        assert_eq!(layers.len(), 4);
        assert!(matches!(layers[1], Shape::Circle(_)), "{:?}", layers[1]);
    }

    #[test]
    fn other_shapes_are_pills_filled_by_the_tint() {
        let tint = Color32::from_rgba_unmultiplied(20, 40, 200, 180);
        for (mat, want) in [(Material::CLEAR, default_fill()), (Material::CLEAR.tinted(tint), tint)] {
            let layers = layers(shapes(sized(100.0, 30.0), 15.0, &mat));
            assert_eq!(layers.len(), 5);
            assert!(matches!(layers[1], Shape::Rect(_)), "{:?}", layers[1]);
            assert_eq!(fill(&layers[1]), want);
        }
    }

    #[test]
    fn edge_only_fallback_has_no_fill() {
        let rect = sized(200.0, 100.0);
        match shapes(rect, 12.0, &Material::PANE_EDGE) {
            Shape::Rect(r) => {
                assert_eq!(r.fill, Color32::TRANSPARENT);
                assert!(r.stroke.width > 0.0 && r.stroke.color.a() > 0);
            }
            other => panic!("more than the rim: {other:?}"),
        }
        let regular = layers(shapes(rect, 12.0, &Material::REGULAR));
        assert!(fill(&regular[1]).a() > 0);
    }

    #[test]
    fn pill_alpha_fades_every_layer() {
        let full = layers(pill(sized(100.0, 30.0), 15, default_fill(), 1.0));
        assert_eq!(color(&full[1]), default_fill());
        assert_eq!(color(&full[3]), default_rim());
        let half = layers(pill(sized(100.0, 30.0), 15, default_fill(), 0.5));
        assert_eq!(full.len(), half.len());
        for (full, half) in full.iter().zip(&half) {
            assert!(color(half).a() < color(full).a(), "{half:?} is not fainter than {full:?}");
        }
    }

    #[test]
    fn circle_without_shadow_has_a_clear_shadow() {
        let layers = layers(circle(Pos2::new(30.0, 30.0), 20.0, default_fill(), default_rim(), 0.0, 1.0));
        assert_eq!(fill(&layers[0]), Color32::TRANSPARENT);
    }
}
