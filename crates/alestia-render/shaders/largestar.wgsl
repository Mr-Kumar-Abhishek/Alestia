// Legacy large-star / glare billboard shader (FR-033).
// Mirrors Celestia v1.7.0 shaders/largestar_{vert,frag}.glsl in portable WGSL.

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    viewport_rcp: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var star_tex: texture_2d<f32>;
@group(0) @binding(2) var star_sampler: sampler;

struct LargeStarVertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(v: LargeStarVertex) -> VsOut {
    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(v.position, 1.0);
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(star_tex, star_sampler, in.uv) * in.color;
}
