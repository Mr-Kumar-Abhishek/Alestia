// 2D R8 glyph-atlas text shader with #2794 linear/sRGB-aware color (FR-032, FR-037).
// Mirrors Celestia v1.7.0 shaders/text_{vert,frag}.glsl in portable WGSL.

struct OverlayUniforms {
    viewport_rcp: vec2<f32>, // (1/width, 1/height)
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: OverlayUniforms;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VsIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let ndc_x = in.position.x * 2.0 * u.viewport_rcp.x - 1.0;
    let ndc_y = 1.0 - in.position.y * 2.0 * u.viewport_rcp.y;
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let coverage = textureSample(atlas_tex, atlas_sampler, in.uv).x;
    return vec4<f32>(in.color.xyz, in.color.w * coverage);
}
