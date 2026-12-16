// A quad drawn as a 4-vertex TRIANGLE_STRIP with no vertex buffer (gl_VertexID), for the blur
// passes and the glass pass. The renderer prepends the #version line.
precision highp float;

// The quad's corners in normalized device coordinates: x0, y0, x1, y1.
uniform vec4 u_quad;

// 0..1 across the quad, y up.
out vec2 v_uv;

void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    v_uv = c;
    gl_Position = vec4(mix(u_quad.xy, u_quad.zw, c), 0.0, 1.0);
}
