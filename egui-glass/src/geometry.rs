//! Pure geometry for the renderer: the area a glass element draws, the region of the
//! framebuffer it reads, its squircle, merging nearby regions, and blur chain level sizes.
//! No GL here, so all of it is unit-tested.

use egui::{Rect, pos2, vec2};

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
    rect.expand(mat.shadow_margin() + 1.0)
}

/// The region of the framebuffer the glass at `rect` (points) reads: `rect` grown by
/// [`Material::margin`], in physical pixels (`ppp` per point), clipped to a framebuffer of
/// `screen_size_px`, with GL's y flipped. `None` when nothing of it is on screen.
pub fn capture_region(rect: Rect, mat: &Material, ppp: f32, screen_size_px: [u32; 2]) -> Option<PxRect> {
    let grown = rect.expand(mat.margin() + 1.0);
    let x0 = (grown.min.x * ppp).floor();
    let y0 = (grown.min.y * ppp).floor();
    let x1 = (grown.max.x * ppp).ceil();
    let y1 = (grown.max.y * ppp).ceil();
    // Checked before clipping: `max` and `min` would swallow a NaN.
    if ![x0, y0, x1, y1].into_iter().all(f32::is_finite) {
        return None;
    }
    let [screen_w, screen_h] = screen_size_px.map(|s| i32::try_from(s).unwrap_or(i32::MAX));
    let clip = |v: f32, max: i32| (v.max(0.0) as i32).min(max);
    let (x0, x1) = (clip(x0, screen_w), clip(x1, screen_w));
    let (y0, y1) = (clip(y0, screen_h), clip(y1, screen_h));
    (x1 > x0 && y1 > y0).then(|| PxRect { x: x0, y: screen_h - y1, w: x1 - x0, h: y1 - y0 })
}

/// The points rect a framebuffer region covers (`ppp` pixels per point, `screen_h` pixels high):
/// the inverse of [`capture_region`]'s scaling and y flip, before its rounding.
pub fn region_points(region: PxRect, ppp: f32, screen_h: i32) -> Rect {
    Rect::from_min_size(pos2(region.x as f32 / ppp, region.top(screen_h) as f32 / ppp), vec2(region.w as f32 / ppp, region.h as f32 / ppp))
}

/// The squircle of a glass `size_px` large with corners of `radius_px`, `smoothing` from 0
/// (circular corners) to 1 (continuous corners). Ports rust-glass's `Corner::Radius`.
pub fn squircle(size_px: [f32; 2], radius_px: f32, smoothing: f32) -> Squircle {
    let half = [size_px[0] * 0.5, size_px[1] * 0.5];
    let hmin = half[0].min(half[1]);
    let r = radius_px.max(0.0).min(hmin);
    // A superellipse of extent 1.35r and exponent 2.83 touches a circle of radius r on the
    // diagonal. The blend towards it needs room past the radius.
    let want = r * 1.35;
    let room = (hmin - r).max(0.0) / (want - r).max(0.01);
    let k = room.clamp(0.0, 1.0) * smoothing.clamp(0.0, 1.0);
    Squircle { half, radii: [lerp(r, want, k).max(0.01); 2], power: lerp(2.0, 2.83, k) }
}

/// Merges regions that come within `gap` pixels of each other (transitively) into their
/// bounding rectangles, so close glass can share one capture. Order: by first appearance.
pub fn merge_close(regions: &[PxRect], gap: i32) -> Vec<PxRect> {
    let mut merged = regions.to_vec();
    let mut i = 0;
    while i < merged.len() {
        match (i + 1..merged.len()).find(|&j| close(merged[i], merged[j], gap)) {
            // The union has grown, so earlier regions may now reach it: start over.
            Some(j) => {
                let other = merged.remove(j);
                merged[i] = union(merged[i], other);
                i = 0;
            }
            None => i += 1,
        }
    }
    merged
}

/// The size of blur chain level `level` for a capture of `size` pixels: halved per level,
/// rounded up, at least 1.
pub fn level_size(size: [i32; 2], level: u32) -> [i32; 2] {
    // In i64, where neither 2^31 nor the sum that rounds up overflows.
    let step = 1_i64 << level.min(31);
    size.map(|s| ((i64::from(s) + step - 1) / step).max(1) as i32)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Whether `a` and `b` are at most `gap` apart along both axes (overlap counts as 0).
fn close(a: PxRect, b: PxRect, gap: i32) -> bool {
    let apart = |a0: i32, al: i32, b0: i32, bl: i32| {
        let start = i64::from(a0).max(i64::from(b0));
        let end = (i64::from(a0) + i64::from(al)).min(i64::from(b0) + i64::from(bl));
        (start - end).max(0)
    };
    apart(a.x, a.w, b.x, b.w) <= i64::from(gap) && apart(a.y, a.h, b.y, b.h) <= i64::from(gap)
}

/// The bounding rectangle of `a` and `b`.
fn union(a: PxRect, b: PxRect) -> PxRect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    PxRect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Vec2, pos2, vec2};

    use super::*;

    const SCREEN: [u32; 2] = [800, 600];

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn px(x: i32, y: i32, w: i32, h: i32) -> PxRect {
        PxRect { x, y, w, h }
    }

    #[test]
    fn draw_rect_grows_by_the_shadow_and_a_point() {
        let r = rect(100.0, 100.0, 100.0, 50.0);
        assert_eq!(draw_rect(r, &Material::REGULAR), r.expand(16.0 + 6.0 + 1.0));
        let flat = Material { shadow: 0.0, ..Material::REGULAR };
        assert_eq!(draw_rect(r, &flat), r.expand(1.0));
    }

    #[test]
    fn capture_region_scales_and_flips() {
        // The margin is 17 (refraction) + 22 (shadow), plus 1: the rect grows by 40 points
        // to (60, 60)..(240, 190), which is (120, 120)..(480, 380) pixels.
        let region = capture_region(rect(100.0, 100.0, 100.0, 50.0), &Material::REGULAR, 2.0, SCREEN);
        assert_eq!(region, Some(px(120, 600 - 380, 360, 260)));
    }

    #[test]
    fn capture_region_clips_to_the_screen() {
        let region = capture_region(rect(-10.0, -10.0, 30.0, 30.0), &Material::REGULAR, 2.0, SCREEN).unwrap();
        assert_eq!(region, px(0, 600 - 120, 120, 120));
        assert_eq!(region.y + region.h, 600);
    }

    #[test]
    fn capture_region_is_none_off_screen_or_for_bad_input() {
        let mat = Material::REGULAR;
        let r = rect(100.0, 100.0, 100.0, 50.0);
        assert_eq!(capture_region(rect(1000.0, 1000.0, 10.0, 10.0), &mat, 2.0, SCREEN), None);
        assert_eq!(capture_region(r, &mat, 2.0, [0, 0]), None);
        for bad in [f32::NAN, f32::INFINITY] {
            assert_eq!(capture_region(Rect::from_min_max(Pos2::ZERO, pos2(bad, 10.0)), &mat, 2.0, SCREEN), None);
            assert_eq!(capture_region(Rect::from_min_size(pos2(bad, 0.0), Vec2::splat(10.0)), &mat, 2.0, SCREEN), None);
            assert_eq!(capture_region(r, &mat, bad, SCREEN), None);
        }
    }

    #[test]
    fn region_points_inverts_capture_region() {
        let mat = Material::REGULAR;
        for (r, ppp) in [(rect(100.0, 100.0, 100.0, 50.0), 2.0), (rect(33.3, 7.7, 41.1, 20.9), 2.0), (rect(10.0, 0.5, 80.0, 30.0), 2.0)] {
            let region = capture_region(r, &mat, ppp, SCREEN).unwrap();
            let back = region_points(region, ppp, SCREEN[1] as i32);
            let want = r.expand(mat.margin());
            // Not clipped here, so the region covers the grown rect and at most a pixel more.
            if region.x > 0 && region.y > 0 {
                assert!(back.contains_rect(want), "{back:?} should contain {want:?}");
                assert!(r.expand(mat.margin() + 1.0 + 1.0 / ppp).contains_rect(back), "{back:?} too large for {r:?}");
            }
        }
    }

    #[test]
    fn region_points_flips_y_near_the_top() {
        // A rect at the top of the screen clips to row 0 from the top.
        let region = capture_region(rect(100.0, 5.0, 100.0, 50.0), &Material::REGULAR, 2.0, SCREEN).unwrap();
        assert_eq!(region.top(600), 0);
        let back = region_points(region, 2.0, 600);
        assert_eq!(back.min.y, 0.0);
        assert_eq!(back.max.y, (5.0 + 50.0 + 40.0) as f32);
    }

    #[test]
    fn top_undoes_the_flip() {
        let region = capture_region(rect(100.0, 100.0, 100.0, 50.0), &Material::REGULAR, 2.0, SCREEN).unwrap();
        assert_eq!(region.top(600), 120);
        assert_eq!(600 - region.top(600) - region.h, region.y);
    }

    #[test]
    fn squircle_smoothing_sets_the_power() {
        assert_eq!(squircle([100.0, 100.0], 0.0, 1.0).power, 2.83);
        assert_eq!(squircle([100.0, 100.0], 0.0, 0.0).power, 2.0);
        let smooth = squircle([100.0, 100.0], 20.0, 1.0);
        assert_eq!(smooth.half, [50.0, 50.0]);
        assert!(smooth.radii.iter().all(|r| (r - 27.0).abs() < 1e-4), "{smooth:?}");
        assert_eq!(smooth.power, 2.83);
    }

    #[test]
    fn squircle_without_room_keeps_circle_ends() {
        let pill = Squircle { half: [20.0, 10.0], radii: [10.0, 10.0], power: 2.0 };
        assert_eq!(squircle([40.0, 20.0], 10.0, 1.0), pill);
        assert_eq!(squircle([40.0, 20.0], 100.0, 1.0), pill);
    }

    #[test]
    fn merge_close_merges_within_the_gap() {
        let a = px(0, 0, 10, 10);
        assert_eq!(merge_close(&[a, px(10, 0, 10, 10)], 0), [px(0, 0, 20, 10)]);
        let b = px(20, 0, 10, 10);
        assert_eq!(merge_close(&[a, b], 10), [px(0, 0, 30, 10)]);
        assert_eq!(merge_close(&[a, b], 9), [a, b]);
        assert_eq!(merge_close(&[], 10), []);
    }

    #[test]
    fn merge_close_is_transitive_and_keeps_order() {
        let (a, b, c) = (px(0, 0, 10, 10), px(15, 0, 10, 10), px(30, 0, 10, 10));
        let far = px(500, 500, 10, 10);
        assert_eq!(merge_close(&[far, a, c, b], 5), [far, px(0, 0, 40, 10)]);
        assert_eq!(merge_close(&[a, far], 5), [a, far]);
    }

    #[test]
    fn level_size_halves_rounding_up() {
        let sizes: Vec<_> = (0..4).map(|l| level_size([100, 51], l)).collect();
        assert_eq!(sizes, [[100, 51], [50, 26], [25, 13], [13, 7]]);
        assert_eq!(level_size([1, 1], 5), [1, 1]);
        assert_eq!(level_size([0, i32::MAX], 0), [1, i32::MAX]);
        assert_eq!(level_size([i32::MAX, 1], 31), [1, 1]);
    }
}
