// Point Spread Function (PSF) star renderer - glow (Spencer 1995 eye-PSF) pass (FR-033).
// Mirrors Celestia v1.7.0 shaders/psfstarglow_{vert,frag}.glsl using instanced quads.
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
    @location(1) alpha: f32,
    @location(2) peak_radiance: f32,
    @location(3) psf_radius: f32,
    @location(4) p04: f32,
    @location(5) limb_radius: f32,
    @location(6) val_limb: f32,
    @location(7) alpha_fade: f32,
    @location(8) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, inst: StarInstance) -> VsOut {
    let corner_x = select(-0.5, 0.5, (vertex_index & 1u) != 0u);
    let corner_y = select(-0.5, 0.5, (vertex_index & 2u) != 0u);
    let uv = vec2<f32>(corner_x + 0.5, corner_y + 0.5);

    let p04 = pow(max(inst.peak_radiance, 0.0), 0.4);
    let r_full = p04 / max(psf.psf_a, 1.0e-5);
    let t_val = psf.min_vis_rad / max(inst.alpha, 1.0e-3);
    let r_eff = min(p04 / (psf.psf_a + pow(t_val, 0.4) / max(psf.psf_b, 1.0e-5)), r_full);

    var fade_exp = 10.0;
    var val_limb = 0.0;
    if inst.limb_radius > 0.0 {
        let base_l = max(p04 / inst.limb_radius - psf.psf_a, 0.0);
        let s_l = base_l * psf.psf_b;
        val_limb = min(s_l * s_l * sqrt(s_l), inst.peak_radiance);
        if val_limb > 0.0 {
            fade_exp = 1.0 + log2(inst.peak_radiance / val_limb);
        }
    }

    let size = 2.0 * r_eff * psf.point_scale;
    var clip = frame.view_proj * vec4<f32>(inst.center, 1.0);
    let ndc_offset = vec2<f32>(corner_x, corner_y) * (2.0 * size) * frame.viewport_rcp;
    clip = vec4<f32>(clip.xy + ndc_offset * clip.w, clip.z, clip.w);

    var out: VsOut;
    out.clip_pos = clip;
    out.color = inst.color;
    out.alpha = inst.alpha;
    out.peak_radiance = inst.peak_radiance;
    out.psf_radius = r_eff;
    out.p04 = p04;
    out.limb_radius = inst.limb_radius;
    out.val_limb = val_limb;
    out.alpha_fade = pow(clamp(inst.alpha, 0.0, 1.0), fade_exp);
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = length(in.uv - vec2<f32>(0.5)) * 2.0 * in.psf_radius;
    if px >= in.psf_radius {
        discard;
    }

    let safe_px = max(px, 1.0e-4);
    let base = in.p04 / safe_px - psf.psf_a;
    if base <= 0.0 {
        discard;
    }
    let s = base * psf.psf_b;
    let val = min(s * s * sqrt(s), in.peak_radiance);

    var brightness = val * in.alpha;
    if in.limb_radius > 0.0 && px < in.limb_radius && in.peak_radiance > 1.0 {
        var t = clamp(1.0 - px / in.limb_radius, 0.0, 1.0);
        t = sqrt(sqrt(sqrt(t)));
        let val_plateau = mix(in.val_limb, in.peak_radiance, t);
        brightness = max(val_plateau * in.alpha_fade, in.val_limb * in.alpha);
    }

    return vec4<f32>(in.color * brightness, 1.0);
}
