// Paul Bourke .map planetarium dome WarpMesh distortion post-process (FR-038).
// Mirrors Celestia v1.7.0 shaders/warpmesh_{vert,frag}.glsl in portable WGSL.

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

struct VsIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) intensity: f32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) intensity: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = vec4<f32>(in.position, 0.0, 1.0);
    out.uv = in.uv;
    out.intensity = in.intensity;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = textureSample(src_tex, src_sampler, in.uv).xyz * in.intensity;
    return vec4<f32>(rgb, 1.0);
}
