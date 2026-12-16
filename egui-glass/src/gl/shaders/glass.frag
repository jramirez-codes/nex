// The glass material, one draw per shape: the drop shadow, the lens (the backdrop magnified
// about the center, bent towards the middle near the outline, blurred, with red bending more
// than blue), the face's vibrance and tint, the luminous body (a white lift), the inner glow,
// the top highlight, the soft band where the surface curves away, and the specular rim, dimmer
// on the side away from the light. With edge_only, only the curved edge band is drawn, fading
// out where it ends, so the glass can lie over content it leaves untouched. The output is premultiplied; the renderer blends it with
// ONE, ONE_MINUS_SRC_ALPHA.
//
// The optics are ported from rust-glass's glass.wgsl and common.wgsl
// (https://github.com/MasterKPG/rust-glass, MIT OR Apache-2.0).
//
// The renderer prepends the version line.
precision highp float;
// ES samplers default to lowp. Desktop GLSL 1.40 only takes float and int here.
#ifdef GL_ES
precision highp sampler2D;
#endif

// The material, see Material::to_uniforms.
uniform vec4 u_params[6];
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

// Signed distance (x) and outward normal (yz) of a rounded rectangle with continuous
// curvature corners (a superellipse of exponent `n`).
vec3 sd_squircle(vec2 p, vec2 half_size, vec2 r_in, float n) {
    vec2 r = max(min(r_in, half_size), vec2(0.001));
    vec2 s = vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    vec2 q = abs(p) - (half_size - r);
    if (q.x > 0.0 && q.y > 0.0) {
        vec2 u = q / r;
        float l = pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        float k = pow(l, 1.0 - n);
        vec2 g = vec2(pow(u.x, n - 1.0), pow(u.y, n - 1.0)) * k / r;
        float len = max(length(g), 1e-5);
        return vec3((l - 1.0) / len, s * g / len);
    }
    vec2 e = q - r;
    if (e.x > e.y) {
        return vec3(e.x, s.x, 0.0);
    }
    return vec3(e.y, 0.0, s.y);
}

// Coverage of a pixel at signed distance `d`. Slightly wider than one pixel, which hides the
// stair steps of nearly straight edges. (smoothstep is undefined for falling edges.)
float edge_aa(float d) {
    return 1.0 - smoothstep(-0.72, 0.72, d);
}

// Profile of a quarter circle bevel: 1 at the rim, falling steeply to 0 at the end of the
// curved part.
float bevel(float t) {
    float u = 1.0 - clamp(t, 0.0, 1.0);
    return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}

float luma(vec3 c) {
    return dot(c, vec3(0.299, 0.587, 0.114));
}

vec3 vibrance(vec3 c, float s) {
    return max(mix(vec3(luma(c)), c, s), vec3(0.0));
}

float gauss(float x) {
    return exp(-x * x);
}

// Level `i` of the blur chain. Samplers can't be indexed dynamically.
vec4 level(int i, vec2 uv) {
    if (i <= 0) {
        return texture(u_l0, uv);
    } else if (i == 1) {
        return texture(u_l1, uv);
    } else if (i == 2) {
        return texture(u_l2, uv);
    } else if (i == 3) {
        return texture(u_l3, uv);
    } else if (i == 4) {
        return texture(u_l4, uv);
    }
    return texture(u_l5, uv);
}

// Level `i` at framebuffer point `q` (y down), clamped to the captured region.
vec4 tap(int i, vec2 q) {
    vec2 uv = vec2((q.x - u_region.x) / u_region.z, 1.0 - (q.y - u_region.y) / u_region.w);
    uv = clamp(uv, 0.0, 1.0) * u_uv_scale[i];
    uv = clamp(uv, 0.5 * u_texel_size[i], u_uv_scale[i] - 0.5 * u_texel_size[i]);
    return level(i, uv);
}

// The backdrop at `q`, blurred with a radius of about `r` pixels.
vec4 sample_bg(vec2 q, float r) {
    // log2(u_level0_scale) accounts for level 0 already being half size on Mobile.
    float lod = log2(1.0 + r * 0.75) + log2(u_level0_scale);
    lod = clamp(lod, 0.0, float(u_levels - 1));
    float base = floor(lod);
    int l0 = int(base);
    return mix(tap(l0, q), tap(min(l0 + 1, u_levels - 1), q), lod - base);
}

void main() {
    float refraction = u_params[0].x;
    float depth_param = u_params[0].y;
    float dispersion = u_params[0].z;
    float blur = u_params[0].w;
    float saturation = u_params[1].x;
    float rim = u_params[1].y;
    float rim_width = u_params[1].z;
    float op = u_params[1].w;
    vec4 tint = u_params[2];
    float shadow = u_params[3].x;
    float shadow_radius = u_params[3].y;
    float shadow_y = u_params[3].z;
    float body = u_params[4].x;
    float glow = u_params[4].y;
    float highlight = u_params[4].z;
    float hl_h = u_params[4].w;
    float rim_far = u_params[5].x;
    float magnify = u_params[5].y;
    float edge_only = u_params[5].z;

    vec2 center = u_shape0.xy;
    vec2 half_size = u_shape0.zw;
    vec2 radii = u_shape1.xy;
    float power = u_shape1.z;

    vec2 p = vec2(gl_FragCoord.x, u_shape1.w - gl_FragCoord.y);
    vec3 f = sd_squircle(p - center, half_size, radii, power);
    float d = f.x;
    vec2 n = f.yz;
    float cov = edge_aa(d);

    // Shadow, under the glass.
    vec4 under = vec4(0.0);
    if (cov < 1.0 && shadow > 0.001) {
        float ds = sd_squircle(p - vec2(0.0, shadow_y) - center, half_size, radii, power).x;
        float soft = 1.0 / (1.0 + exp(ds / (max(shadow_radius, 0.5) * 0.38)));
        under = vec4(0.0, 0.0, 0.0, clamp(shadow * soft, 0.0, 1.0) * op);
    }

    // Where there is neither body nor shadow this is zero, and the blend keeps the pixel.
    if (cov <= 0.0) {
        o_color = under;
        return;
    }

    float depth = max(-d, 0.0);

    // Edge-only glass leaves the middle untouched, and fades out before it gets there, which
    // hides the seam where the capture (half size on Mobile) meets the untouched pixels.
    if (edge_only > 0.5 && depth >= depth_param) {
        o_color = vec4(0.0);
        return;
    }
    float edge_fade = edge_only > 0.5 ? 1.0 - smoothstep(depth_param * 0.55, depth_param, depth) : 1.0;

    // Lens. The shift is negative: the edge shows the backdrop from further inside.
    float shift = -refraction * bevel(depth / max(depth_param, 0.5));
    // The rim of real glass stays clearer than its body.
    float blur_r = blur * mix(0.45, 1.0, smoothstep(0.0, max(depth_param, 1.0), depth));

    // Magnification, about the center.
    vec2 m = center + (p - center) / magnify;

    vec4 bg;
    if (u_mobile < 0.5 && abs(shift * dispersion) > 0.35) {
        vec4 mid = sample_bg(m + n * shift, blur_r);
        bg.r = sample_bg(m + n * shift * (1.0 + dispersion), blur_r).r;
        bg.g = mid.g;
        bg.b = sample_bg(m + n * shift * (1.0 - dispersion), blur_r).b;
        bg.a = mid.a;
    } else {
        bg = sample_bg(m + n * shift, blur_r);
    }
    float back_a = bg.a;
    vec3 c = bg.rgb / max(back_a, 1e-4);

    // Face: vibrancy and tint. Colored glass keeps its hue but follows the brightness behind.
    c = vibrance(c, mix(1.0, saturation, op));
    float lum = luma(c);
    float ta = tint.a * op;
    vec3 toned = tint.rgb * (0.86 + 0.26 * lum) + vec3(0.05 * lum);
    c = mix(c, toned, ta);

    // The luminous body: white lifted over the whole face.
    c = mix(c, vec3(1.0), body * op);

    // The inner glow, strongest just inside the outline.
    float g = glow * op * exp(-depth / max(depth_param * 0.6, 1.0));
    c = mix(c, vec3(1.0), g * 0.5);

    // The top highlight, gone at hl_h of the height (t is 0 at the top edge).
    float t = (p.y - (center.y - half_size.y)) / max(2.0 * half_size.y, 1.0);
    float h = highlight * op * pow(max(1.0 - t / max(hl_h, 0.01), 0.0), 2.0);
    c = mix(c, vec3(1.0), h);

    // The end of the glass: a soft band where the surface curves away.
    float band_w = max(min(depth_param * 0.55, min(half_size.x, half_size.y) * 0.5), 2.0);
    float band = 1.0 - smoothstep(0.0, band_w, depth);
    c = mix(c, vec3(0.0), band * band * 0.05 * op);

    // Directional light from the upper left (y down).
    vec2 light = normalize(vec2(-0.45, -0.89));
    float facing = dot(n, light);
    float near = max(facing, 0.0);
    float far = max(-facing, 0.0);

    // The specular rim: a fine line that fades softly into the body.
    float sd = -d;
    float rw = max(rim_width, 0.9);
    float line = gauss((sd - rw * 0.55) / (rw * 0.68));
    float soft = exp(-max(sd, 0.0) / (rw * 3.2));
    float profile = 0.55 * line + 0.45 * soft;
    float dir = pow(near, 1.6) + rim_far * pow(far, 1.2);
    // The constant part dims with the far side too.
    float key = 0.34 * mix(rim_far, 1.0, near) + 0.66 * min(dir, 1.0);
    vec3 rim_rgb = mix(vec3(1.0), min(vibrance(c, 1.4) * 1.5 + 0.15, vec3(1.0)), 0.25);
    float rim_a = clamp(rim * key * profile, 0.0, 1.0) * op;
    c = mix(c, rim_rgb, rim_a);

    // The glass stays as transparent as what is behind it, except where its layers add to it.
    float body_a = back_a + (1.0 - back_a) * max(max(ta, rim_a), max(body * op, max(h, g * 0.5)));
    float a = cov * smoothstep(0.0, 0.25, op) * body_a * edge_fade;
    vec4 glass = vec4(clamp(c, 0.0, 1.0) * a, a);
    o_color = glass + under * (1.0 - a);
}
