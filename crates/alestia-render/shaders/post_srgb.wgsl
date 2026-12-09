// Linear HDR -> tone-mapping -> IEC 61966-2-1 sRGB post-process shader (FR-032).
// Mirrors Celestia v1.7.0 shaders/srgb_frag.glsl in portable WGSL.

struct PostProcessUniforms {
    exposure: f32,
    tone_map_mode: u32,
    convert_to_srgb: u32,
    _pad: u32,
};

@group(0) @binding(0) var hdr_tex: texture_2d<f32>;
@group(0) @binding(1) var hdr_sampler: sampler;
@group(0) @binding(2) var<uniform> post: PostProcessUniforms;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VsOut {
    // Fullscreen triangle covering NDC [-1, 1] without a vertex buffer.
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    var out: VsOut;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(0.5 * x + 0.5, 0.5 - 0.5 * y);
    return out;
}

fn sanitize_channel(v: f32) -> f32 {
    // NaN fails self-equality; clamp finite values to Rgba16Float max (65504.0).
    if !(v == v) {
        return 0.0;
    }
    return clamp(v, 0.0, 65504.0);
}

fn linear_to_srgb_channel(v: f32) -> f32 {
    if !(v == v) {
        return 0.0;
    }
    let c = clamp(v, 0.0, 1.0);
    let higher = 1.055 * pow(c, 1.0 / 2.4) - 0.055;
    let lower = 12.92 * c;
    return select(lower, higher, c >= 0.0031308);
}

fn linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_channel(rgb.x),
        linear_to_srgb_channel(rgb.y),
        linear_to_srgb_channel(rgb.z),
    );
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var color = textureSample(hdr_tex, hdr_sampler, in.uv);

    if post.tone_map_mode != 0u {
        let clamped = vec3<f32>(
            sanitize_channel(color.x),
            sanitize_channel(color.y),
            sanitize_channel(color.z),
        );
        let x = post.exposure * clamped;
        if post.tone_map_mode == 1u {
            // Manual exponential tone mapping: 1 - exp(-E * L).
            color = vec4<f32>(vec3<f32>(1.0) - exp(-x), color.w);
        } else if post.tone_map_mode == 2u {
            // Narkowicz ACES filmic approximation.
            let mapped = clamp(
                (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14),
                vec3<f32>(0.0),
                vec3<f32>(1.0),
            );
            color = vec4<f32>(mapped, color.w);
        } else {
            // Reinhard operator.
            color = vec4<f32>(x / (vec3<f32>(1.0) + x), color.w);
        }
    }

    if post.convert_to_srgb != 0u {
        color = vec4<f32>(linear_to_srgb(color.xyz), color.w);
    } else {
        color = vec4<f32>(clamp(color.xyz, vec3<f32>(0.0), vec3<f32>(1.0)), color.w);
    }

    return color;
}
