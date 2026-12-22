//! The blur chain's render targets: one RGBA8 texture and framebuffer per level, kept
//! between frames. Textures only grow.

use glow::HasContext as _;

/// One level of the chain.
pub(super) struct Target {
    pub(super) texture: glow::Texture,
    pub(super) fbo: glow::Framebuffer,
    /// The texture's size; the level may use less of it.
    pub(super) size: [i32; 2],
}

impl Target {
    /// A target without storage: [`Target::ensure`] it before use.
    pub(super) fn new(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: `gl` is the current context. The texture is bound on the active unit only
        // while its parameters are set.
        unsafe {
            let texture = gl.create_texture()?;
            let fbo = match gl.create_framebuffer() {
                Ok(fbo) => fbo,
                Err(err) => {
                    gl.delete_texture(texture);
                    return Err(err);
                }
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(Self { texture, fbo, size: [0, 0] })
        }
    }

    /// Deletes its texture and framebuffer from `gl`, which must be the context they belong to.
    pub(super) fn delete(self, gl: &glow::Context) {
        // SAFETY: the texture and framebuffer belong to `gl`, and `self` is consumed so
        // neither is used again.
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.texture);
        }
    }

    /// Makes the texture at least `size`. When it reallocates, it leaves the target's
    /// framebuffer and texture bound and returns `Ok(true)`.
    pub(super) fn ensure(&mut self, gl: &glow::Context, size: [i32; 2]) -> Result<bool, String> {
        if size[0] <= self.size[0] && size[1] <= self.size[1] {
            return Ok(false);
        }
        let size = [size[0].max(self.size[0]), size[1].max(self.size[1])];
        // SAFETY: the texture and framebuffer belong to `gl`, the current context; no pixel
        // data is read.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                size[0],
                size[1],
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texture), 0);
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                self.size = [0, 0];
                return Err(format!("a {}x{} framebuffer is incomplete ({status:#x})", size[0], size[1]));
            }
        }
        self.size = size;
        Ok(true)
    }
}

pub(super) fn delete_chain(gl: &glow::Context, chain: Vec<Target>) {
    for target in chain {
        target.delete(gl);
    }
}
