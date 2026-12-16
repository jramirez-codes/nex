//! Text checks on the GLSL sources: what the renderer relies on, and what GLSL ES 3.00 and
//! GLSL 3.30 core don't both accept. Nothing here compiles them.

const BLUR: &str = include_str!("../src/gl/shaders/blur.frag");
const GLASS: &str = include_str!("../src/gl/shaders/glass.frag");

#[test]
fn sources_stay_portable() {
    for src in [BLUR, GLASS] {
        for banned in ["#version", "textureLod", "texelFetch", "textureSize"] {
            assert!(!src.contains(banned), "{banned} in:\n{src}");
        }
    }
}

#[test]
fn fragment_shaders_set_precision_and_output() {
    for src in [BLUR, GLASS] {
        let first = src.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with("//"));
        assert_eq!(first, Some("precision highp float;"));
        assert!(src.contains("out vec4 o_color;"));
    }
}

fn assert_declares(src: &str, uniforms: &[&str]) {
    for uniform in uniforms {
        let line = format!("uniform {uniform};");
        assert!(src.lines().any(|l| l == line), "missing `{line}`");
    }
}

#[test]
fn glass_declares_its_uniforms() {
    assert_declares(
        GLASS,
        &[
            "vec4 u_params[6]",
            "vec4 u_shape0",
            "vec4 u_shape1",
            "vec4 u_region",
            "int u_levels",
            "sampler2D u_l0",
            "sampler2D u_l1",
            "sampler2D u_l2",
            "sampler2D u_l3",
            "sampler2D u_l4",
            "sampler2D u_l5",
            "vec2 u_uv_scale[6]",
            "vec2 u_texel_size[6]",
            "float u_level0_scale",
            "float u_mobile",
        ],
    );
}

#[test]
fn blur_declares_its_uniforms() {
    assert_declares(BLUR, &["sampler2D u_src", "vec2 u_texel", "vec2 u_src_scale"]);
}

#[test]
fn glass_reads_the_body_and_lens_params() {
    for param in ["u_params[4]", "u_params[5]"] {
        let read = GLASS.lines().any(|l| l.trim_start().starts_with("float ") && l.contains(param));
        assert!(read, "{param} is never read");
    }
}

#[test]
fn glass_credits_rust_glass() {
    let header: String = GLASS.lines().take_while(|line| line.starts_with("//")).collect();
    assert!(header.contains("MasterKPG/rust-glass"));
}
