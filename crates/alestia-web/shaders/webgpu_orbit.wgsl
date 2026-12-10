// Alestia interactive 3D orbiting Earth + Rayleigh limb atmosphere + ACES HDR tone mapping
// Portable WebGPU WGSL module validated via naga in alestia-web.

struct OrbitUniforms {
    yaw_rad: f32,
    pitch_rad: f32,
    exposure: f32,
    aspect: f32,
};

@group(0) @binding(0)
var<uniform> u: OrbitUniforms;

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let pos = positions[idx];
    var out: VertexOut;
    out.clip_pos = vec4<f32>(pos, 0.0, 1.0);
    out.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return out;
}

fn rot_y(a: f32) -> mat3x3<f32> {
    let c = cos(a);
    let s = sin(a);
    return mat3x3<f32>(
        vec3<f32>(c, 0.0, -s),
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(s, 0.0, c),
    );
}

fn rot_x(a: f32) -> mat3x3<f32> {
    let c = cos(a);
    let s = sin(a);
    return mat3x3<f32>(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, c, s),
        vec3<f32>(0.0, -s, c),
    );
}

fn background_star(uv: vec2<f32>) -> vec3<f32> {
    let px = u32(max(uv.x * 640.0, 0.0));
    let py = u32(max(uv.y * 480.0, 0.0));
    let yaw_off = bitcast<u32>(i32(u.yaw_rad * 143.23945));
    let pitch_off = bitcast<u32>(i32(u.pitch_rad * 143.23945));
    let sx = px + yaw_off;
    let sy = py + pitch_off;
    var h = (sx * 0x9e3779b1u) ^ (sy * 0x85ebca77u);
    h = h ^ (h >> 15u);
    h = h * 0x2c1b3c6du;
    h = h ^ (h >> 12u);
    if (h & 0x03ffu) == 0u {
        let tint = (h >> 16u) & 3u;
        if tint == 0u {
            return vec3<f32>(0.85, 0.92, 1.35);
        } else if tint == 1u {
            return vec3<f32>(1.2, 0.95, 0.65);
        }
        return vec3<f32>(0.95, 0.95, 0.95);
    }
    return vec3<f32>(0.004, 0.007, 0.014);
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    let clamped = clamp(c, 0.0, 1.0);
    if clamped <= 0.0031308 {
        return clamped * 12.92;
    }
    return 1.055 * pow(clamped, 1.0 / 2.4) - 0.055;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let extent = 1.32;
    let nx = (in.uv.x * 2.0 - 1.0) * extent * u.aspect;
    let ny = (1.0 - in.uv.y * 2.0) * extent;
    let r2 = nx * nx + ny * ny;

    let rot = rot_y(u.yaw_rad) * rot_x(u.pitch_rad);
    let light_dir = normalize(rot * vec3<f32>(0.85, 0.22, 0.48));
    let light_color = vec3<f32>(1.85, 1.85, 1.85);

    var linear_rgb: vec3<f32>;
    if r2 <= 1.0 {
        let nz = sqrt(max(1.0 - r2, 0.0));
        let view_pos = vec3<f32>(nx, ny, nz);
        let world_pos = transpose(rot) * view_pos;
        let continent = clamp(
            sin(world_pos.x * 4.2) * cos(world_pos.y * 3.7) + sin(world_pos.z * 3.1),
            -1.0,
            1.0,
        );
        let is_land = continent > 0.18;
        let tex = select(vec3<f32>(0.14, 0.34, 0.76), vec3<f32>(0.32, 0.58, 0.28), is_land);
        let spec_mask = select(0.85, 0.08, is_land);
        let city = vec3<f32>(1.0, 0.78, 0.32) * (0.45 + 0.55 * abs(sin(world_pos.x * 11.0)));
        let night_col = select(vec3<f32>(0.0), city, is_land);

        let cloud_phase = world_pos.y * 6.5 + sin(world_pos.x * 2.5);
        let cloud_alpha = (0.5 + 0.5 * cos(cloud_phase)) * 0.55 * 0.38;
        let albedo = mix(tex, vec3<f32>(0.95, 0.96, 1.0), cloud_alpha);

        let n_dot_l = dot(view_pos, light_dir);
        let diff = max(n_dot_l, 0.0);
        let half_v = normalize(light_dir + vec3<f32>(0.0, 0.0, 1.0));
        let spec = pow(max(dot(view_pos, half_v), 0.0), 28.0) * spec_mask * (1.0 - cloud_alpha);
        let night_blend = smoothstep(0.1, -0.2, n_dot_l) * 0.9 * (1.0 - cloud_alpha * 0.6);

        let surface = (albedo * diff + vec3<f32>(0.72) * spec) * light_color + night_col * night_blend;
        let rim = pow(1.0 - nz, 2.6) * max(n_dot_l, 0.05);
        linear_rgb = surface + vec3<f32>(0.18, 0.48, 0.95) * (rim * 0.65);
    } else if r2 <= 1.24 {
        let r = sqrt(r2);
        let falloff = exp(-(r - 1.0) * 14.0);
        let limb_dir = normalize(vec3<f32>(nx, ny, 0.0));
        let sun_side = smoothstep(-0.35, 0.65, dot(limb_dir, light_dir));
        let halo = vec3<f32>(0.22, 0.55, 1.25) * (falloff * (0.12 + 0.95 * sun_side));
        linear_rgb = halo + background_star(in.uv);
    } else {
        linear_rgb = background_star(in.uv);
    }

    let mapped = aces_tonemap(linear_rgb * max(u.exposure, 0.05));
    let srgb = vec3<f32>(
        linear_to_srgb_channel(mapped.x),
        linear_to_srgb_channel(mapped.y),
        linear_to_srgb_channel(mapped.z),
    );
    return vec4<f32>(srgb, 1.0);
}
