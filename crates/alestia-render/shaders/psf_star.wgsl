// Point Spread Function (PSF) star renderer - point (cone) pass (FR-033, #2781).
// Mirrors Celestia v1.7.0 shaders/psfstarpoint_{vert,frag}.glsl using instanced quads.
// Outputs relative linear RGB with additive blending into the Rgba16Float HDR target.

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    viewport_rcp: vec2<f32>,
    _pad: vec2<f32>,
};

struct PsfUniforms {
    point_radius: f32,
    point_scale: f32,
    psf_a: f32,
    psf_b: f32,
    min_vis_rad: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<uniform> psf: PsfUniforms;

struct StarInstance {
    @location(0) center: vec3<f32>,
    @location(1) peak_radiance: f32,
    @location(2) color: vec3<f32>,
    @location(3) alpha: f32,
    @location(4) limb_radius: f32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) peak_radiance: f32,
    @location(2) point_size: f32,
    @location(3) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, inst: StarInstance) -> VsOut {
    // 4-vertex triangle-strip quad corners in [-0.5, +0.5].
    let corner_x = select(-0.5, 0.5, (vertex_index & 1u) != 0u);
    let corner_y = select(-0.5, 0.5, (vertex_index & 2u) != 0u);
    let uv = vec2<f32>(corner_x + 0.5, corner_y + 0.5);

    let size = 2.0 * psf.point_radius * psf.point_scale;
    var clip = frame.view_proj * vec4<f32>(inst.center, 1.0);
    // Expand quad by `size` physical pixels in clip space (NDC width = 2).
    let ndc_offset = vec2<f32>(corner_x, corner_y) * (2.0 * size) * frame.viewport_rcp;
    clip = vec4<f32>(clip.xy + ndc_offset * clip.w, clip.z, clip.w);

    var out: VsOut;
    out.clip_pos = clip;
    out.color = inst.color;
    out.peak_radiance = inst.peak_radiance;
    out.point_size = size;
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d = (in.uv - vec2<f32>(0.5)) * in.point_size;
    let px = length(d) / max(psf.point_scale, 1.0e-5);
    let falloff = clamp(1.0 - px / max(psf.point_radius, 1.0e-5), 0.0, 1.0);
    let radiance = in.color * (falloff * in.peak_radiance);
    return vec4<f32>(radiance, 1.0);
}
