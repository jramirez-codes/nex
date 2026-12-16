// STUB: replaced by the dual-Kawase downsample. The renderer prepends the #version line.
precision highp float;

// The level above: its texture, the size of one of its texels in uv (1 / texture size), and
// the part of the texture the level uses (used size / texture size).
uniform sampler2D u_src;
uniform vec2 u_texel;
uniform vec2 u_src_scale;

in vec2 v_uv;
out vec4 o_color;

void main() {
    o_color = texture(u_src, v_uv * u_src_scale);
}
