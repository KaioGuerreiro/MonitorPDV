struct QuadUniforms {
    uv_scale: vec2<f32>,
    uv_offset: vec2<f32>,
    /// 0 = Fill/Cover (UV transformed), 1 = Contain (letterbox check)
    mode: u32,
    /// Padding for 16-byte alignment
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var<uniform> u: QuadUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var t_plane0: texture_2d<f32>;
@group(0) @binding(3) var t_plane1: texture_2d<f32>;
@group(0) @binding(4) var t_plane2: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    // Full-viewport quad using 2 triangles (6 vertices)
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0)
    );
    var uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0)
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[vid], 0.0, 1.0);
    out.uv = uvs[vid] * u.uv_scale + u.uv_offset;
    return out;
}

fn bt601_to_rgb(y_raw: f32, u_raw: f32, v_raw: f32) -> vec3<f32> {
    let y = max(0.0, y_raw - (16.0 / 255.0)) * 1.1643836;
    let u_c = u_raw - 0.5;
    let v_c = v_raw - 0.5;
    let r = y + 1.5960268 * v_c;
    let g = y - 0.3917623 * u_c - 0.8129676 * v_c;
    let b = y + 2.0172321 * u_c;
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn out_of_bounds(uv: vec2<f32>) -> bool {
    return uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0;
}

@fragment
fn fs_yv12(in: VsOut) -> @location(0) vec4<f32> {
    if (u.mode == 1u && out_of_bounds(in.uv)) {
        return vec4<f32>(0.02, 0.027, 0.043, 1.0);
    }
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let y = textureSample(t_plane0, s_linear, uv).r;
    // PlayCtrl T_YV12 stores Y, then V (plane1), then U (plane2).
    let v = textureSample(t_plane1, s_linear, uv).r;
    let u_ch = textureSample(t_plane2, s_linear, uv).r;
    return vec4<f32>(bt601_to_rgb(y, u_ch, v), 1.0);
}

@fragment
fn fs_nv12(in: VsOut) -> @location(0) vec4<f32> {
    if (u.mode == 1u && out_of_bounds(in.uv)) {
        return vec4<f32>(0.02, 0.027, 0.043, 1.0);
    }
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let y = textureSample(t_plane0, s_linear, uv).r;
    // NV12 interleaves U (r) and V (g) in a single Rg8Unorm texture.
    let uv_sample = textureSample(t_plane1, s_linear, uv).rg;
    return vec4<f32>(bt601_to_rgb(y, uv_sample.r, uv_sample.g), 1.0);
}

@fragment
fn fs_rgba(in: VsOut) -> @location(0) vec4<f32> {
    if (u.mode == 1u && out_of_bounds(in.uv)) {
        return vec4<f32>(0.02, 0.027, 0.043, 1.0);
    }
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let c = textureSample(t_plane0, s_linear, uv);
    return vec4<f32>(c.rgb, 1.0);
}
