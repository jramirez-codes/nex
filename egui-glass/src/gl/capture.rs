//! Capturing the backdrop: the blit of the region into level 0 of a chain and the blur passes
//! down the rest of it.

use glow::HasContext as _;

use crate::geometry::PxRect;
use crate::gl::draw::FULL_QUAD;
use crate::gl::program::Programs;
use crate::gl::targets::Target;

/// The most GL errors left by earlier drawing that are cleared before the first capture is
/// checked (a driver keeps one flag per kind of error, so a few reads empty them).
const MAX_STALE_ERRORS: usize = 16;

/// [`capture`], and on the first capture on a context (`checked` false) a check for GL errors.
pub(super) fn capture_checked(
    gl: &glow::Context,
    programs: &Programs,
    chain: &mut [Target],
    fbo: Option<glow::Framebuffer>,
    region: PxRect,
    sizes: &[[i32; 2]],
    checked: &mut bool,
) -> Result<(), String> {
    let first = !*checked;
    if first {
        // Errors left by earlier drawing would be taken for the capture's.
        // SAFETY: only reads and clears the current context's error flags.
        for _ in 0..MAX_STALE_ERRORS {
            if unsafe { gl.get_error() } == glow::NO_ERROR {
                break;
            }
        }
    }
    let result = capture(gl, programs, chain, fbo, region, sizes).and_then(|()| {
        // The first blit on a context is where an unsupported framebuffer shows.
        // SAFETY: only reads the current context's error flag.
        let error = if first { unsafe { gl.get_error() } } else { glow::NO_ERROR };
        if error == glow::NO_ERROR { Ok(()) } else { Err(format!("GL error {error:#x} while capturing the backdrop")) }
    });
    *checked = true;
    result
}

/// Copies `region` of `fbo` into level 0 of `chain` and blurs it down the chain, whose levels
/// are `sizes`.
fn capture(
    gl: &glow::Context,
    programs: &Programs,
    chain: &mut [Target],
    fbo: Option<glow::Framebuffer>,
    region: PxRect,
    sizes: &[[i32; 2]],
) -> Result<(), String> {
    // SAFETY: egui_glow's context is current inside its paint callback.
    unsafe { gl.active_texture(glow::TEXTURE0) };
    // Before any binding below: reallocating rebinds the framebuffer and texture.
    for (target, size) in chain.iter_mut().zip(sizes) {
        target.ensure(gl, *size)?;
    }
    let (Some(first), Some(size0)) = (chain.first(), sizes.first()) else { return Ok(()) };
    // SAFETY: the context is current and every object belongs to it. No level is sampled
    // while it's the one being drawn to.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, fbo);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(first.fbo));
        let PxRect { x, y, w, h } = region;
        gl.blit_framebuffer(x, y, x + w, y + h, 0, 0, size0[0], size0[1], glow::COLOR_BUFFER_BIT, glow::LINEAR);

        let blur = &programs.blur;
        gl.disable(glow::BLEND);
        gl.use_program(Some(blur.program));
        gl.bind_vertex_array(Some(programs.vao));
        gl.uniform_1_i32(blur.src.as_ref(), 0);
        gl.uniform_4_f32_slice(blur.quad.as_ref(), &FULL_QUAD);
        for (pair, used) in chain.windows(2).zip(sizes.windows(2)) {
            let ([source, target], [source_used, target_used]) = (pair, used) else { continue };
            let [tw, th] = source.size.map(|v| v.max(1) as f32);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            gl.viewport(0, 0, target_used[0], target_used[1]);
            gl.bind_texture(glow::TEXTURE_2D, Some(source.texture));
            gl.uniform_2_f32(blur.texel.as_ref(), 1.0 / tw, 1.0 / th);
            gl.uniform_2_f32(blur.src_scale.as_ref(), source_used[0] as f32 / tw, source_used[1] as f32 / th);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }
    Ok(())
}
