// Tidal distortion / Roche-lobe plume shader (FR-036).
// Mirrors Celestia v1.7.0 shaders/tidal_{vert,frag}.glsl in portable WGSL.

struct TidalUniforms {
    view_proj: mat4x4<f32>,
    view_rot: mat4x4<f32>, // upper-left 3x3 stores camera-aligned orientation
    params: vec4<f32>,     // x = tidal_size, y = brightness, z = pixel_weight
};

@group(0) @binding(0) var<uniform> u: TidalUniforms;
@group(0) @binding(1) var tidal_tex: texture_2d<f32>;
@group(0) @binding(2) var color_tex: texture_2d<f32>;
@group(0) @binding(3) var tidal_sampler: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) uv_and_color_idx: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_index: f32,
    @location(2) alpha_scale: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let rotated = (u.view_rot * vec4<f32>(in.position, 0.0)).xyz * u.params.x;
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(rotated, 1.0);
    out.uv = in.uv_and_color_idx.xy;
    out.color_index = in.uv_and_color_idx.z;
    out.alpha_scale = min(1.0, 2.0 * u.params.y * u.params.z);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = textureSample(color_tex, tidal_sampler, vec2<f32>(in.color_index, 0.5)).xyz;
    let mask = textureSample(tidal_tex, tidal_sampler, in.uv).x;
    return vec4<f32>(rgb, clamp(in.alpha_scale * mask, 0.0, 1.0));
}
