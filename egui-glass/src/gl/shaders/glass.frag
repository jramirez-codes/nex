// STUB: replaced by the port of rust-glass's glass.wgsl. The renderer prepends the #version
// line.
precision highp float;

// The material, see Material::to_uniforms.
uniform vec4 u_params[4];
// The shape in framebuffer pixels, y down: center.xy, half.xy; then radii.xy, power, and the
// framebuffer's height (to turn gl_FragCoord y down).
uniform vec4 u_shape0;
uniform vec4 u_shape1;
// The captured region in framebuffer pixels, y down: x, y, w, h.
uniform vec4 u_region;
// The blur chain: level 0 is the capture, each next level half the size. u_levels is how
// many there are (at most 6); u_uv_scale[i] the part of level i's texture in use (used size /
// texture size); u_texel_size[i] one texel of level i's texture in uv (1 / texture size);
// u_level0_scale the capture's resolution against the framebuffer (1 or 0.5). Textures hold
// rows bottom up (GL), like the framebuffer they were copied from.
uniform int u_levels;
uniform sampler2D u_l0;
uniform sampler2D u_l1;
uniform sampler2D u_l2;
uniform sampler2D u_l3;
uniform sampler2D u_l4;
uniform sampler2D u_l5;
uniform vec2 u_uv_scale[6];
uniform vec2 u_texel_size[6];
uniform float u_level0_scale;
// 1 on Quality::Mobile: single-tap dispersion.
uniform float u_mobile;

in vec2 v_uv;
out vec4 o_color;

void main() {
    o_color = vec4(0.0);
}
