//! Compiling and linking a shader program. Failures come back as the driver's log.

use glow::HasContext as _;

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
