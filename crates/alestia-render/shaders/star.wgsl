// Legacy point/fuzzy star billboard shader (FR-033).
// Mirrors Celestia v1.7.0 shaders/star_{vert,frag}.glsl in portable WGSL.

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    viewport_rcp: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var star_tex: texture_2d<f32>;
@group(0) @binding(2) var star_sampler: sampler;

struct LegacyStarInstance {
    @location(0) center: vec3<f32>,
    @location(1) size_px: f32,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, inst: LegacyStarInstance) -> VsOut {
    let corner_x = select(-0.5, 0.5, (vertex_index & 1u) != 0u);
    let corner_y = select(-0.5, 0.5, (vertex_index & 2u) != 0u);
    let uv = vec2<f32>(corner_x + 0.5, corner_y + 0.5);

    var clip = frame.view_proj * vec4<f32>(inst.center, 1.0);
    let ndc_offset = vec2<f32>(corner_x, corner_y) * (2.0 * inst.size_px) * frame.viewport_rcp;
    clip = vec4<f32>(clip.xy + ndc_offset * clip.w, clip.z, clip.w);

    var out: VsOut;
    out.clip_pos = clip;
    out.color = inst.color;
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(star_tex, star_sampler, in.uv) * in.color;
}
