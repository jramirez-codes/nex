//! The glass pass: one quad that samples the blurred chain, and putting GL state back after it.

use egui::{PaintCallbackInfo, Rect};
use glow::HasContext as _;

use crate::Quality;
use crate::geometry::{self, PxRect};
use crate::gl::program::Programs;
use crate::gl::targets::Target;
use crate::material::Material;

/// The most chain levels the glass shader samples (`u_l0`..`u_l5`).
pub(super) const MAX_LEVELS: usize = 6;

/// Corners of the quad covering the whole viewport, in normalized device coordinates.
pub(super) const FULL_QUAD: [f32; 4] = [-1.0, -1.0, 1.0, 1.0];

/// The `u_uv_scale` and `u_texel_size` arrays for levels using `used` pixels of textures of
/// `textures` pixels. Slots past the last level repeat level 0's.
fn chain_uniforms(used: &[[i32; 2]], textures: &[[i32; 2]]) -> ([f32; 2 * MAX_LEVELS], [f32; 2 * MAX_LEVELS]) {
    let mut uv_scale = [0.0; 2 * MAX_LEVELS];
    let mut texel = [0.0; 2 * MAX_LEVELS];
    let levels = used.len().min(textures.len());
    for slot in 0..MAX_LEVELS {
        let level = if slot < levels { slot } else { 0 };
        let (Some(used), Some(texture)) = (used.get(level), textures.get(level)) else { break };
        for axis in 0..2 {
            let size = texture[axis].max(1) as f32;
            uv_scale[2 * slot + axis] = used[axis] as f32 / size;
            texel[2 * slot + axis] = 1.0 / size;
        }
    }
    (uv_scale, texel)
}

/// The glass element's outline, in points, and the framebuffer it's on.
pub(super) struct Shape {
    pub(super) rect: Rect,
    pub(super) radius: f32,
    pub(super) ppp: f32,
    pub(super) screen: [u32; 2],
}

/// One glass to draw, from the chain it samples.
pub(super) struct GlassDraw<'a> {
    pub(super) info: &'a PaintCallbackInfo,
    pub(super) fbo: Option<glow::Framebuffer>,
    pub(super) shape: Shape,
    pub(super) mat: &'a Material,
    pub(super) region: PxRect,
    pub(super) quality: Quality,
    pub(super) sizes: &'a [[i32; 2]],
    /// The chain to sample: the scratch chain or a cache entry's.
    pub(super) chain: &'a [Target],
}

pub(super) fn draw_glass(gl: &glow::Context, programs: &Programs, draw: &GlassDraw<'_>) {
    let GlassDraw { info, fbo, shape: _, mat, region, quality, sizes, chain } = *draw;
    let Some(first) = chain.first() else { return };
    let Shape { rect, radius, ppp, screen } = draw.shape;
    let squircle = geometry::squircle([rect.width() * ppp, rect.height() * ppp], radius * ppp, mat.corner_smoothing);
    let center = rect.center();
    let screen_h = screen[1] as i32;
    let textures: Vec<[i32; 2]> = chain.iter().map(|t| t.size).collect();
    let (uv_scale, texel) = chain_uniforms(sizes, &textures);
    let viewport = info.viewport_in_pixels();
    let clip = info.clip_rect_in_pixels();
    let glass = &programs.glass;
    // SAFETY: the context is current and every object belongs to it. `fbo`, drawn to, is not
    // one of the sampled levels' framebuffers.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        gl.viewport(viewport.left_px, viewport.from_bottom_px, viewport.width_px, viewport.height_px);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px, clip.height_px);
        gl.enable(glow::BLEND);
        gl.blend_equation(glow::FUNC_ADD);
        gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        gl.use_program(Some(glass.program));
        gl.bind_vertex_array(Some(programs.vao));

        gl.uniform_4_f32_slice(glass.quad.as_ref(), &FULL_QUAD);
        gl.uniform_4_f32_slice(glass.params.as_ref(), mat.to_uniforms(ppp).as_flattened());
        gl.uniform_4_f32(glass.shape0.as_ref(), center.x * ppp, center.y * ppp, squircle.half[0], squircle.half[1]);
        gl.uniform_4_f32(glass.shape1.as_ref(), squircle.radii[0], squircle.radii[1], squircle.power, screen_h as f32);
        gl.uniform_4_f32(glass.region.as_ref(), region.x as f32, region.top(screen_h) as f32, region.w as f32, region.h as f32);
        gl.uniform_1_i32(glass.levels.as_ref(), chain.len() as i32);
        gl.uniform_2_f32_slice(glass.uv_scale.as_ref(), &uv_scale);
        gl.uniform_2_f32_slice(glass.texel_size.as_ref(), &texel);
        gl.uniform_1_f32(glass.level0_scale.as_ref(), quality.capture_scale());
        gl.uniform_1_f32(glass.mobile.as_ref(), if quality == Quality::Mobile { 1.0 } else { 0.0 });
        for ((unit, sampler), slot) in (0u32..).zip(&glass.samplers).zip(0usize..) {
            let level = chain.get(slot).unwrap_or(first);
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(level.texture));
            gl.uniform_1_i32(sampler.as_ref(), unit as i32);
        }
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
    }
}

/// Puts back what egui_glow doesn't reset after a callback, and unbinds our objects.
pub(super) fn restore(gl: &glow::Context, fbo: Option<glow::Framebuffer>, screen: [u32; 2]) {
    // SAFETY: the context is current inside the paint callback.
    unsafe {
        for unit in (0..MAX_LEVELS as u32).rev() {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        gl.viewport(0, 0, screen[0] as i32, screen[1] as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_chain_slots_repeat_level_0() {
        let used = [[100, 60], [50, 30], [25, 15], [13, 8]];
        let textures = [[200, 120], [100, 30], [25, 15], [16, 8]];
        let (uv_scale, texel) = chain_uniforms(&used, &textures);
        assert_eq!(uv_scale[..8], [0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 0.8125, 1.0]);
        assert_eq!(texel[2..4], [0.01, 1.0 / 30.0]);
        for slot in [4, 5] {
            assert_eq!(uv_scale[2 * slot..2 * slot + 2], uv_scale[..2]);
            assert_eq!(texel[2 * slot..2 * slot + 2], texel[..2]);
        }
    }
}
