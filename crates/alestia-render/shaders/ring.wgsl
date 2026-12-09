// Planetary ring shader with optical-depth alpha, forward/back phase scattering,
// and oblate planet-on-ring shadow (FR-035, #2785, #2786).

struct RingUniforms {
    model_view_proj: mat4x4<f32>,
    camera_pos_local: vec4<f32>,
    light_dir_local: vec4<f32>,  // xyz = unit dir to star, w = apparent angular radius
    light_color: vec4<f32>,      // rgb = linear radiance
    ring_tint: vec4<f32>,        // rgb = linear tint
    planet_inv_axes: vec4<f32>,  // xyz = 1 / planet semi-axes
};

@group(0) @binding(0) var<uniform> u: RingUniforms;
@group(0) @binding(1) var ring_tex: texture_2d<f32>;
@group(0) @binding(2) var ring_sampler: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.model_view_proj * vec4<f32>(in.position, 1.0);
    out.local_pos = in.position;
    out.uv = in.uv;
    return out;
}

fn planet_shadow(pos: vec3<f32>) -> f32 {
    let p = pos * u.planet_inv_axes.xyz;
    let l = normalize(u.light_dir_local.xyz * u.planet_inv_axes.xyz);
    let proj = dot(p, l);
    if proj >= 0.0 {
        return 1.0;
    }
    let dist_axis = length(p - l * proj);
    let penumbra = max((-proj) * max(u.light_dir_local.w, 0.0), 0.005);
    let inner = max(1.0 - penumbra, 0.0);
    let outer = 1.0 + penumbra;
    let t = clamp((dist_axis - inner) / max(outer - inner, 1.0e-5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sample = textureSample(ring_tex, ring_sampler, vec2<f32>(in.uv.x, 0.5));
    let v = normalize(u.camera_pos_local.xyz - in.local_pos);
    let l = normalize(u.light_dir_local.xyz);

    let sin_view = max(abs(v.y), 0.08);
    let base_a = clamp(sample.w, 0.0, 1.0);
    let eff_a = select(1.0 - pow(1.0 - base_a, 1.0 / sin_view), 1.0, base_a >= 0.999);

    let shadow = planet_shadow(in.local_pos);
    let cos_phase = clamp(dot(l, v), -1.0, 1.0);
    let phase = 0.55 + 0.35 * (0.5 * (cos_phase + 1.0)) + 0.10 * (1.0 - abs(cos_phase));

    let rgb = sample.xyz * u.ring_tint.xyz * u.light_color.xyz * (shadow * phase);
    return vec4<f32>(rgb, eff_a);
}
