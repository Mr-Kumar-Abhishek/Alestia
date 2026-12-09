// Procedural comet ion & dust tail shader (FR-036).
// Mirrors Celestia v1.7.0 shaders/comet_{vert,frag}.glsl in portable WGSL.

struct CometUniforms {
    model_view_proj: mat4x4<f32>,
    color_and_fade: vec4<f32>, // rgb = linear tail color, w = fade_factor
    view_dir: vec4<f32>,       // xyz = unit view direction
};

@group(0) @binding(0) var<uniform> u: CometUniforms;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) brightness: f32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) shade: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.model_view_proj * vec4<f32>(in.position, 1.0);
    out.shade = abs(dot(u.view_dir.xyz, in.normal) * in.brightness * u.color_and_fade.w);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(u.color_and_fade.xyz, clamp(in.shade, 0.0, 1.0));
}
