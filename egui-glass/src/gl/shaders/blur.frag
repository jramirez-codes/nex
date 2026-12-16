// The dual-Kawase downsample: one level of the blur chain from the one above it (the weights of
// rust-glass's blur.wgsl). The renderer prepends the version line.
precision highp float;
// ES samplers default to lowp, which the weighted sum would overflow. Desktop GLSL 1.40 only
// takes float and int here.
#ifdef GL_ES
precision highp sampler2D;
#endif

// The level above: its texture, the size of one of its texels in uv (1 / texture size), and
// the part of the texture the level uses (used size / texture size).
uniform sampler2D u_src;
uniform vec2 u_texel;
uniform vec2 u_src_scale;

in vec2 v_uv;
out vec4 o_color;

// The source at `uv`, kept inside the used part of the texture.
vec4 tap(vec2 uv) {
    return texture(u_src, clamp(uv, 0.5 * u_texel, u_src_scale - 0.5 * u_texel));
}

void main() {
    vec2 uv = v_uv * u_src_scale;
    vec4 sum = 4.0 * tap(uv);
    sum += tap(uv + u_texel * vec2(-1.0, -1.0));
    sum += tap(uv + u_texel * vec2(1.0, -1.0));
    sum += tap(uv + u_texel * vec2(-1.0, 1.0));
    sum += tap(uv + u_texel * vec2(1.0, 1.0));
    o_color = sum / 8.0;
}
