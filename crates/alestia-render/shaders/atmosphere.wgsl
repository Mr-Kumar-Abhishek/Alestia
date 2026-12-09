// Rayleigh and Henyey-Greenstein Mie atmospheric limb scattering shader (FR-035).

struct AtmosphereUniforms {
    model_view_proj: mat4x4<f32>,
    camera_pos_local: vec4<f32>,
    light_dir_local: vec4<f32>,
    light_color: vec4<f32>,
    radii_and_scales: vec4<f32>,   // x=planet_r, y=outer_r, z=rayleigh_h, w=mie_h
    rayleigh_and_mie: vec4<f32>,   // xyz=rayleigh_coeff, w=mie_coeff
    absorption_and_g: vec4<f32>,   // xyz=absorption_coeff, w=mie_asymmetry
    config_flags: vec4<f32>,       // x=segment_count, y=separate_scales
};

@group(0) @binding(0) var<uniform> u: AtmosphereUniforms;

struct VsIn {
    @location(0) position: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.model_view_proj * vec4<f32>(in.position, 1.0);
    out.local_pos = in.position;
    return out;
}

fn ray_sphere(origin: vec3<f32>, dir: vec3<f32>, radius: f32) -> vec2<f32> {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return vec2<f32>(1.0, -1.0);
    }
    let r = sqrt(disc);
    return vec2<f32>(-b - r, -b + r);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let origin = u.camera_pos_local.xyz;
    let dir = normalize(in.local_pos - origin);
    let l_dir = normalize(u.light_dir_local.xyz);

    let planet_r = u.radii_and_scales.x;
    let outer_r = u.radii_and_scales.y;
    let hit_outer = ray_sphere(origin, dir, outer_r);
    if hit_outer.y <= 0.0 || hit_outer.x > hit_outer.y {
        discard;
    }

    let t_start = max(hit_outer.x, 0.0);
    var t_end = hit_outer.y;
    let hit_planet = ray_sphere(origin, dir, planet_r);
    if hit_planet.x <= hit_planet.y && hit_planet.x > t_start {
        t_end = min(t_end, hit_planet.x);
    }
    if t_end <= t_start {
        discard;
    }

    let steps = clamp(i32(u.config_flags.x), 1, 16);
    let ds = (t_end - t_start) / f32(steps);
    let h_r = max(u.radii_and_scales.z, 0.1);
    let h_m = select(h_r, max(u.radii_and_scales.w, 0.1), u.config_flags.y > 0.5);
    let r_coeff = u.rayleigh_and_mie.xyz;
    let m_coeff = u.rayleigh_and_mie.w;
    let abs_coeff = u.absorption_and_g.xyz;
    let g = clamp(u.absorption_and_g.w, -0.99, 0.99);

    let cos_theta = clamp(dot(dir, l_dir), -1.0, 1.0);
    let pi = 3.14159265;
    let phase_r = (3.0 / (16.0 * pi)) * (1.0 + cos_theta * cos_theta);
    let g2 = g * g;
    let denom = max(1.0 + g2 - 2.0 * g * cos_theta, 1.0e-5);
    let phase_m = ((1.0 - g2) / (4.0 * pi)) / (denom * sqrt(denom));

    var depth_r = 0.0;
    var depth_m = 0.0;
    var accum_r = vec3<f32>(0.0);
    var accum_m = vec3<f32>(0.0);

    for (var i = 0; i < steps; i = i + 1) {
        let t_mid = t_start + (f32(i) + 0.5) * ds;
        let pos = origin + dir * t_mid;
        let alt = max(length(pos) - planet_r, 0.0);

        let dr = exp(-alt / h_r) * ds;
        let dm = exp(-alt / h_m) * ds;
        depth_r = depth_r + dr;
        depth_m = depth_m + dm;

        let l_planet = ray_sphere(pos, l_dir, planet_r);
        if l_planet.x <= l_planet.y && (l_planet.x > 0.0 || l_planet.y > 0.0) {
            continue;
        }
        let l_outer = ray_sphere(pos, l_dir, outer_r);
        let dl = max(l_outer.y, 0.0) * 0.25;
        var ld_r = 0.0;
        var ld_m = 0.0;
        for (var j = 0; j < 4; j = j + 1) {
            let lp = pos + l_dir * ((f32(j) + 0.5) * dl);
            let lh = max(length(lp) - planet_r, 0.0);
            ld_r = ld_r + exp(-lh / h_r) * dl;
            ld_m = ld_m + exp(-lh / h_m) * dl;
        }

        let tau = (r_coeff + abs_coeff) * (depth_r + ld_r)
            + vec3<f32>(m_coeff * 1.11) * (depth_m + ld_m);
        let atten = exp(-tau);
        accum_r = accum_r + atten * dr;
        accum_m = accum_m + atten * dm;
    }

    let view_tau = (r_coeff + abs_coeff) * depth_r + vec3<f32>(m_coeff * 1.11) * depth_m;
    let trans = exp(-view_tau);
    let scattered = u.light_color.xyz * (accum_r * r_coeff * phase_r + accum_m * m_coeff * phase_m);
    let alpha = clamp(1.0 - (trans.x + trans.y + trans.z) / 3.0, 0.0, 1.0);
    return vec4<f32>(scattered, alpha);
}
