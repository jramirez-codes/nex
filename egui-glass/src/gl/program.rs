//! The two shader programs and their uniform locations; compiling and linking. Failures come
//! back as the driver's log.

use glow::HasContext as _;

use crate::gl::draw::MAX_LEVELS;
use crate::gl::glsl::{BLUR_FRAG, GLASS_FRAG, QUAD_VERT};

pub(super) struct BlurProgram {
    pub(super) program: glow::Program,
    pub(super) quad: Option<glow::UniformLocation>,
    pub(super) src: Option<glow::UniformLocation>,
    pub(super) texel: Option<glow::UniformLocation>,
    pub(super) src_scale: Option<glow::UniformLocation>,
}

pub(super) struct GlassProgram {
    pub(super) program: glow::Program,
    pub(super) quad: Option<glow::UniformLocation>,
    pub(super) params: Option<glow::UniformLocation>,
    pub(super) shape0: Option<glow::UniformLocation>,
    pub(super) shape1: Option<glow::UniformLocation>,
    pub(super) region: Option<glow::UniformLocation>,
    pub(super) levels: Option<glow::UniformLocation>,
    pub(super) samplers: [Option<glow::UniformLocation>; MAX_LEVELS],
    pub(super) uv_scale: Option<glow::UniformLocation>,
    pub(super) texel_size: Option<glow::UniformLocation>,
    pub(super) level0_scale: Option<glow::UniformLocation>,
    pub(super) mobile: Option<glow::UniformLocation>,
}

/// The programs the renderer draws with on one GL context.
pub(super) struct Programs {
    pub(super) blur: BlurProgram,
    pub(super) glass: GlassProgram,
    /// Empty: the quads have no vertex attributes, but core profiles need one bound.
    pub(super) vao: glow::VertexArray,
}

impl Programs {
    /// Links both programs with the `#version` line `version` and looks up their uniforms.
    /// On failure, what was already created stays with the context; this happens at most once per context.
    pub(super) fn new(gl: &glow::Context, version: &str) -> Result<Self, String> {
        let blur = link(gl, version, QUAD_VERT, BLUR_FRAG)?;
        let glass = link(gl, version, QUAD_VERT, GLASS_FRAG)?;
        // SAFETY: `gl` is the current context and both programs were just linked on it.
        let (blur, glass, vao) = unsafe {
            let blur_at = |name: &str| gl.get_uniform_location(blur, name);
            let glass_at = |name: &str| gl.get_uniform_location(glass, name);
            let blur = BlurProgram {
                program: blur,
                quad: blur_at("u_quad"),
                src: blur_at("u_src"),
                texel: blur_at("u_texel"),
                src_scale: blur_at("u_src_scale"),
            };
            let glass = GlassProgram {
                program: glass,
                quad: glass_at("u_quad"),
                params: glass_at("u_params"),
                shape0: glass_at("u_shape0"),
                shape1: glass_at("u_shape1"),
                region: glass_at("u_region"),
                levels: glass_at("u_levels"),
                samplers: std::array::from_fn(|i| glass_at(&format!("u_l{i}"))),
                uv_scale: glass_at("u_uv_scale"),
                texel_size: glass_at("u_texel_size"),
                level0_scale: glass_at("u_level0_scale"),
                mobile: glass_at("u_mobile"),
            };
            (blur, glass, gl.create_vertex_array()?)
        };
        Ok(Self { blur, glass, vao })
    }
}

/// A program of `vert` and `frag`, each prefixed with the `#version` line.
pub(super) fn link(gl: &glow::Context, version: &str, vert: &str, frag: &str) -> Result<glow::Program, String> {
    let vert = compile(gl, glow::VERTEX_SHADER, &format!("{version}{vert}"))?;
    let frag = match compile(gl, glow::FRAGMENT_SHADER, &format!("{version}{frag}")) {
        Ok(frag) => frag,
        Err(err) => {
            // SAFETY: `vert` was just created on `gl`, the current context.
            unsafe { gl.delete_shader(vert) };
            return Err(err);
        }
    };
    // SAFETY: both shaders were just compiled on `gl`, the current context, and the program is
    // used only while it exists.
    unsafe {
        let linked = gl.create_program().and_then(|program| {
            gl.attach_shader(program, vert);
            gl.attach_shader(program, frag);
            gl.link_program(program);
            let result = if gl.get_program_link_status(program) {
                Ok(program)
            } else {
                let log = gl.get_program_info_log(program);
                gl.delete_program(program);
                Err(format!("link: {log}"))
            };
            if result.is_ok() {
                gl.detach_shader(program, vert);
                gl.detach_shader(program, frag);
            }
            result
        });
        gl.delete_shader(vert);
        gl.delete_shader(frag);
        linked
    }
}

fn compile(gl: &glow::Context, kind: u32, source: &str) -> Result<glow::Shader, String> {
    // SAFETY: `gl` is the current context; the shader is used only while it exists.
    unsafe {
        let shader = gl.create_shader(kind)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if gl.get_shader_compile_status(shader) {
            return Ok(shader);
        }
        let log = gl.get_shader_info_log(shader);
        gl.delete_shader(shader);
        let stage = if kind == glow::VERTEX_SHADER { "vertex" } else { "fragment" };
        Err(format!("{stage} shader: {log}"))
    }
}
