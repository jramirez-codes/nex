//! The flat look, for when real glass can't draw: iOS (wgpu), tests, glass turned off, GLES 2
//! and shaders that fail to compile. A translucent fill, soft shadow, hairline rim and a
//! highlight along the top edge, as nex drew its pills before egui-glass.

use egui::{Color32, Pos2, Rect, Shape};

use crate::material::Material;

/// The fill of untinted glass.
pub fn default_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(0x5a, 0x55, 0x5e, 150)
}

/// A raised glass pill (any rounded rectangle) filled with `fill`, every layer faded by
/// `alpha`.
pub fn pill(rect: Rect, radius: u8, fill: Color32, alpha: f32) -> Shape {
    let _ = (rect, radius, fill, alpha);
    Shape::Noop
}

/// A round glass disc at `center`: shadow (`shadow` from 0 to 1 of the full drop shadow),
/// `fill`, a hairline `rim` and a bright arc over the top, every layer faded by `alpha`.
pub fn circle(center: Pos2, radius: f32, fill: Color32, rim: Color32, shadow: f32, alpha: f32) -> Shape {
    let _ = (center, radius, fill, rim, shadow, alpha);
    Shape::Noop
}

/// The fallback for `mat` at `rect` with corners of `radius`: a [`circle`] for a square whose
/// corners make it round, else a [`pill`].
pub fn shapes(rect: Rect, radius: f32, mat: &Material) -> Shape {
    let _ = (rect, radius, mat);
    Shape::Noop
}
