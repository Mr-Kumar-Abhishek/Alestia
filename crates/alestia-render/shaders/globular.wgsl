// Globular cluster instanced star-sprite shader with close-range core dissolution (FR-037).
// Mirrors Celestia v1.7.0 shaders/globular_{vert,frag}.glsl in portable WGSL.

struct GlobularUniforms {
    view_proj: mat4x4<f32>,
    model_rot: mat4x4<f32>,
    offset_and_clip: vec4<f32>,  // xyz = observer offset (ly), w = clip_distance (100.0)
    params: vec4<f32>,           // x = brightness, y = pixel_weight, z = scale, w = viewport_rcp_x
    viewport_rcp: vec4<f32>,     // xy = (1/w, 1/h)
};

@group(0) @binding(0) var<uniform> u: GlobularUniforms;
@group(0) @binding(1) var color_tex: texture_2d<f32>;
@group(0) @binding(2) var star_tex: texture_2d<f32>;
@group(0) @binding(3) var dso_sampler: sampler;

struct GlobularInstance {
    @location(0) position: vec3<f32>,
    @location(1) star_size: f32,
    @location(2) rel_star_density: f32,
    @location(3) color_index: f32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_index: f32,
    @location(2) alpha: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, inst: GlobularInstance) -> VsOut {
    let cx = select(-0.5, 0.5, (vertex_index & 1u) != 0u);
    let cy = select(-0.5, 0.5, (vertex_index & 2u) != 0u);
    let uv = vec2<f32>(cx + 0.5, cy + 0.5);

    let p = (u.model_rot * vec4<f32>(inst.position, 0.0)).xyz;
    let br = 2.0 * u.params.x;
    let clip_dist = max(u.offset_and_clip.w, 1.0);
    let obs_ratio = min(length(p + u.offset_and_clip.xyz) / clip_dist, 1.0);
    let size_px = br * inst.star_size * u.params.z * obs_ratio;

    var clip = u.view_proj * vec4<f32>(p, 1.0);
    let ndc_offset = vec2<f32>(cx, cy) * (2.0 * size_px) * u.viewport_rcp.xy;
    clip = vec4<f32>(clip.xy + ndc_offset * clip.w, clip.z, clip.w);

    var out: VsOut;
    out.clip_pos = clip;
    out.uv = uv;
    out.color_index = inst.color_index;
    out.alpha = clamp(br * (1.0 - u.params.y * inst.rel_star_density), 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = textureSample(color_tex, dso_sampler, vec2<f32>(in.color_index, 0.5)).xyz;
    let mask = textureSample(star_tex, dso_sampler, in.uv).x;
    return vec4<f32>(rgb, clamp(in.alpha * mask, 0.0, 1.0));
}
