// Planetary surface shader: diffuse, normal/bump, specular ocean, night-lights,
// animated clouds, eclipse umbra/penumbra shadows, and ring shadows (FR-034).

struct PlanetUniforms {
    model_view_proj: mat4x4<f32>,
    model_matrix: mat4x4<f32>,
    camera_pos_local: vec4<f32>,
    light_dir_local: vec4<f32>,   // xyz = unit dir to star, w = apparent star angular radius (rad)
    light_color: vec4<f32>,       // rgb = linear star radiance, w = ambient
    diffuse_tint: vec4<f32>,      // rgb = linear tint, w = lunar_lambert
    specular_tint: vec4<f32>,     // rgb = linear specular tint, w = specular_power
    night_cloud_params: vec4<f32>, // x = night_strength, y = cloud_opacity, z = cloud_u_offset, w = ring_inner
    ring_shadow_params: vec4<f32>, // x = ring_outer, y = ring_opacity, z = eclipse_count, w = uv_scale_u
    eclipse_sphere_0: vec4<f32>,   // xyz = occluder center (local), w = occluder radius
    eclipse_sphere_1: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PlanetUniforms;
@group(0) @binding(1) var surface_sampler: sampler;
@group(0) @binding(2) var diffuse_tex: texture_2d<f32>;
@group(0) @binding(3) var normal_tex: texture_2d<f32>;
@group(0) @binding(4) var specular_tex: texture_2d<f32>;
@group(0) @binding(5) var night_tex: texture_2d<f32>;
@group(0) @binding(6) var cloud_tex: texture_2d<f32>;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.model_view_proj * vec4<f32>(in.position, 1.0);
    out.local_pos = in.position;
    out.normal = in.normal;
    out.tangent = in.tangent;
    out.uv = in.uv;
    return out;
}

fn eclipse_factor(pos: vec3<f32>, light_dir: vec3<f32>, star_ang_rad: f32, sphere: vec4<f32>) -> f32 {
    if sphere.w <= 0.0 {
        return 1.0;
    }
    let to_occ = sphere.xyz - pos;
    let proj = dot(to_occ, light_dir);
    if proj <= 0.0 {
        return 1.0;
    }
    let perp = sqrt(max(dot(to_occ, to_occ) - proj * proj, 0.0));
    let star_r = proj * max(star_ang_rad, 0.0);
    let penumbra = sphere.w + star_r;
    let umbra = max(sphere.w - star_r, 0.0);
    if perp >= penumbra {
        return 1.0;
    }
    if umbra > 0.0 && perp <= umbra {
        return 0.0;
    }
    let t = clamp((perp - umbra) / max(penumbra - umbra, 1.0e-5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn ring_shadow_factor(pos: vec3<f32>, light_dir: vec3<f32>) -> f32 {
    let r_in = u.night_cloud_params.w;
    let r_out = u.ring_shadow_params.x;
    let r_op = u.ring_shadow_params.y;
    if r_out <= r_in || r_op <= 0.0 || abs(light_dir.y) < 1.0e-5 {
        return 1.0;
    }
    let t = -pos.y / light_dir.y;
    if t <= 0.0 {
        return 1.0;
    }
    let hit = pos + light_dir * t;
    let r = length(hit.xz);
    if r < r_in || r > r_out {
        return 1.0;
    }
    return clamp(1.0 - r_op, 0.0, 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n_base = normalize(in.normal);
    let t_vec = normalize(in.tangent.xyz);
    let b_vec = cross(n_base, t_vec) * in.tangent.w;

    let n_sample = textureSample(normal_tex, surface_sampler, in.uv).xyz * 2.0 - vec3<f32>(1.0);
    let n = normalize(t_vec * n_sample.x + b_vec * n_sample.y + n_base * max(n_sample.z, 0.001));

    let l = normalize(u.light_dir_local.xyz);
    let v = normalize(u.camera_pos_local.xyz - in.local_pos);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, v), 0.0);

    var atten = ring_shadow_factor(in.local_pos, l);
    if u.ring_shadow_params.z > 0.5 {
        atten = atten * eclipse_factor(in.local_pos, l, u.light_dir_local.w, u.eclipse_sphere_0);
    }
    if u.ring_shadow_params.z > 1.5 {
        atten = atten * eclipse_factor(in.local_pos, l, u.light_dir_local.w, u.eclipse_sphere_1);
    }

    let ll_weight = clamp(u.diffuse_tint.w, 0.0, 1.0);
    let lommel = n_dot_l / max(n_dot_l + n_dot_v, 1.0e-4);
    let diffuse_term = mix(n_dot_l, lommel, ll_weight);
    let lighting = vec3<f32>(u.light_color.w) + u.light_color.xyz * (diffuse_term * atten);

    let albedo = textureSample(diffuse_tex, surface_sampler, in.uv).xyz * u.diffuse_tint.xyz;
    let spec_mask = textureSample(specular_tex, surface_sampler, in.uv).x;
    let half_v = normalize(l + v);
    let spec = pow(max(dot(n, half_v), 0.0), max(u.specular_tint.w, 1.0)) * spec_mask * atten;

    let night = textureSample(night_tex, surface_sampler, in.uv).xyz;
    let day_factor = clamp(n_dot_l * 4.0, 0.0, 1.0);
    let surface_rgb = albedo * lighting
        + u.specular_tint.xyz * u.light_color.xyz * spec
        + night * (u.night_cloud_params.x * (1.0 - day_factor));

    let cloud_uv = vec2<f32>(fract(in.uv.x + u.night_cloud_params.z), in.uv.y);
    let cloud = textureSample(cloud_tex, surface_sampler, cloud_uv);
    let cloud_alpha = clamp(cloud.w * u.night_cloud_params.y, 0.0, 1.0);
    let final_rgb = mix(surface_rgb, cloud.xyz * lighting, cloud_alpha);

    return vec4<f32>(final_rgb, 1.0);
}
