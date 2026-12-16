//! Pure geometry for the renderer: the area a glass element draws, the region of the
//! framebuffer it reads, its squircle, merging nearby regions, and blur chain level sizes.
//! No GL here, so all of it is unit-tested.

use egui::Rect;

use crate::material::Material;

/// A rectangle of the framebuffer in physical pixels, in GL's convention: `y` counts from the
/// bottom edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PxRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PxRect {
    /// Its top edge counted from the top of a framebuffer `screen_h` pixels high (y down).
    pub fn top(&self, screen_h: i32) -> i32 {
        screen_h - (self.y + self.h)
    }
}

/// A rounded rectangle for the shader's `sd_squircle`, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Squircle {
    /// Half the width and height.
    pub half: [f32; 2],
    /// The corner extents along x and y.
    pub radii: [f32; 2],
    /// The superellipse exponent of the corners: 2 is a circle.
    pub power: f32,
}

/// The area the glass element at `rect` (points) draws: `rect` grown by its shadow and one
/// point for antialiasing. This is the paint callback's rect.
pub fn draw_rect(rect: Rect, mat: &Material) -> Rect {
    let _ = mat;
    rect
}

/// The region of the framebuffer the glass at `rect` (points) reads: `rect` grown by
/// [`Material::margin`], in physical pixels (`ppp` per point), clipped to a framebuffer of
/// `screen_size_px`, with GL's y flipped. `None` when nothing of it is on screen.
pub fn capture_region(rect: Rect, mat: &Material, ppp: f32, screen_size_px: [u32; 2]) -> Option<PxRect> {
    let _ = (rect, mat, ppp, screen_size_px);
    None
}

/// The squircle of a glass `size_px` large with corners of `radius_px`, `smoothing` from 0
/// (circular corners) to 1 (continuous corners). Ports rust-glass's `Corner::Radius`.
pub fn squircle(size_px: [f32; 2], radius_px: f32, smoothing: f32) -> Squircle {
    let _ = smoothing;
    Squircle { half: [size_px[0] * 0.5, size_px[1] * 0.5], radii: [radius_px; 2], power: 2.0 }
}

/// Merges regions that come within `gap` pixels of each other (transitively) into their
/// bounding rectangles, so close glass can share one capture. Order: by first appearance.
pub fn merge_close(regions: &[PxRect], gap: i32) -> Vec<PxRect> {
    let _ = gap;
    regions.to_vec()
}

/// The size of blur chain level `level` for a capture of `size` pixels: halved per level,
/// rounded up, at least 1.
pub fn level_size(size: [i32; 2], level: u32) -> [i32; 2] {
    let _ = level;
    size
}
