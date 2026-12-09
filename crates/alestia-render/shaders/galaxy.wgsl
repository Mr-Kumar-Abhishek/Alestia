// Galaxy instanced sprite-blob shader (FR-037).
// Mirrors Celestia v1.7.0 shaders/galaxy_{vert,frag}.glsl in portable WGSL.

struct GalaxyUniforms {
    view_proj: mat4x4<f32>,
    model_matrix: mat4x4<f32>,
    view_rot: mat4x4<f32>,
    size_and_brightness: vec4<f32>, // x = galaxy_size, y = brightness
};

@group(0) @binding(0) var<uniform> u: GalaxyUniforms;
@group(0) @binding(1) var color_tex: texture_2d<f32>;
@group(0) @binding(2) var galaxy_tex: texture_2d<f32>;
@group(0) @binding(3) var dso_sampler: sampler;

struct BlobInstance {
    @location(0) position: vec3<f32>,
    @location(1) blob_size: f32,
    @location(2) color_index: f32,
    @location(3) blob_brightness: f32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color_index: f32,
    @location(2) alpha: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, inst: BlobInstance) -> VsOut {
    let cx = select(-1.0, 1.0, (vertex_index & 1u) != 0u);
    let cy = select(-1.0, 1.0, (vertex_index & 2u) != 0u);
    let uv = vec2<f32>(0.5 * cx + 0.5, 0.5 * cy + 0.5);

    let s = u.size_and_brightness.x * inst.blob_size;
    let p = u.model_matrix * vec4<f32>(inst.position, 1.0);
    let dist = max(length(p.xyz), 1.0e-5);
    let screen_frac = s / dist;

    var out: VsOut;
    out.uv = uv;
    out.color_index = inst.color_index;
    if screen_frac >= 0.1 {
        out.clip_pos = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        out.alpha = 0.0;
        return out;
    }

    let offset = (u.view_rot * vec4<f32>(cx * s, cy * s, 0.0, 0.0)).xyz;
    out.alpha = (0.1 - screen_frac) * inst.blob_brightness * u.size_and_brightness.y;
    out.clip_pos = u.view_proj * vec4<f32>(p.xyz + offset, 1.0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = textureSample(color_tex, dso_sampler, vec2<f32>(in.color_index, 0.5)).xyz;
    let mask = textureSample(galaxy_tex, dso_sampler, in.uv).x;
    return vec4<f32>(rgb, clamp(in.alpha * mask, 0.0, 1.0));
}
