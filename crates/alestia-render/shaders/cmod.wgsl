// CMOD / 3DS spacecraft & asteroid mesh shader with sRGB-correct linear materials (FR-036, #2784).

struct CmodUniforms {
    model_view_proj: mat4x4<f32>,
    camera_pos_local: vec4<f32>,
    light_dir_local: vec4<f32>,
    light_color: vec4<f32>,
    diffuse_and_opacity: vec4<f32>, // rgb = resolved linear diffuse, w = opacity
    specular_and_power: vec4<f32>,  // rgb = resolved linear specular, w = specular_power
    emissive_and_tex: vec4<f32>,    // rgb = resolved linear emissive, w = has_diffuse_tex
};

@group(0) @binding(0) var<uniform> u: CmodUniforms;
@group(0) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.model_view_proj * vec4<f32>(in.position, 1.0);
    out.local_pos = in.position;
    out.normal = in.normal;
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let l = normalize(u.light_dir_local.xyz);
    let v = normalize(u.camera_pos_local.xyz - in.local_pos);
    let n_dot_l = max(dot(n, l), 0.0);

    let tex_color = textureSample(diffuse_tex, tex_sampler, in.uv);
    let base_rgb = select(vec3<f32>(1.0), tex_color.xyz, u.emissive_and_tex.w > 0.5)
        * u.diffuse_and_opacity.xyz
        * in.color.xyz;

    let half_v = normalize(l + v);
    let spec = pow(max(dot(n, half_v), 0.0), max(u.specular_and_power.w, 1.0));
    let rgb = base_rgb * (vec3<f32>(0.02) + u.light_color.xyz * n_dot_l)
        + u.specular_and_power.xyz * u.light_color.xyz * spec
        + u.emissive_and_tex.xyz;
    let alpha = clamp(u.diffuse_and_opacity.w * in.color.w * select(1.0, tex_color.w, u.emissive_and_tex.w > 0.5), 0.0, 1.0);

    return vec4<f32>(rgb, alpha);
}
