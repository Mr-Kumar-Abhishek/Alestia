#![deny(unsafe_code)]
//! WebAssembly (`wasm32-unknown-unknown`) bindings and browser entrypoint for Alestia.

use std::fmt::Write as _;

use alestia_render::{
    ALL_SHADERS, AtmosphereParams, GoldenScene, HdrOutputConfig, LightSource, PlanetMaterial,
    ToneMappingMode, integrate_atmosphere_limb, post_process_pixel, render_golden_scene,
    shade_planet_surface, validate_wgsl,
};
use alestia_util::{
    AssociativeArray, Color, Parser, R128, Value, replace_greek_letter_abbr, strnatcasecmp,
};
use glam::{Mat3, Vec3, Vec4};
use wasm_bindgen::prelude::wasm_bindgen;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Maximum single-axis viewport dimension exposed to browser callers.
const MAX_WEB_VIEWPORT: u32 = 512;

/// Portable WebGPU WGSL shader module for hardware-accelerated 3D Earth orbit rendering.
const WEBGPU_ORBIT_WGSL: &str = include_str!("../shaders/webgpu_orbit.wgsl");

const SCENE_CATALOG: &[(&str, &str, GoldenScene)] = &[
    (
        "earth_terminator",
        "Earth Day/Night Terminator",
        GoldenScene::EarthDayNightTerminator,
    ),
    (
        "earth_eclipse",
        "Earth Solar Eclipse Umbra",
        GoldenScene::EarthSolarEclipseUmbra,
    ),
    (
        "earth_atmosphere",
        "Earth Rayleigh Limb Atmosphere",
        GoldenScene::EarthBlueLimbAtmosphere,
    ),
    (
        "mars_atmosphere",
        "Mars Dusty Mie Limb Atmosphere",
        GoldenScene::MarsDustyLimbAtmosphere,
    ),
    (
        "saturn_rings",
        "Saturn Equatorial Ring Transit",
        GoldenScene::SaturnRingTransit,
    ),
    (
        "andromeda_galaxy",
        "Andromeda (Sb) Spiral Galaxy",
        GoldenScene::AndromedaSpiralGalaxy,
    ),
    (
        "omega_centauri",
        "Omega Centauri Globular Cluster",
        GoldenScene::OmegaCentauriGlobular,
    ),
    (
        "comet_tails",
        "Comet Ion & Curved Dust Tail",
        GoldenScene::CometIonAndDustTail,
    ),
    (
        "cmod_spacecraft",
        "CMOD Spacecraft (Linear sRGB)",
        GoldenScene::CmodSpacecraftLinearSrgb,
    ),
    (
        "psf_starfield",
        "PSF HDR Starfield (Default)",
        GoldenScene::PsfStarfieldDefault,
    ),
    (
        "psf_high_exposure",
        "PSF HDR Starfield (High Exposure)",
        GoldenScene::PsfStarfieldHighExposure,
    ),
    (
        "psf_aces",
        "PSF HDR Starfield (ACES Tone Map)",
        GoldenScene::PsfStarfieldAcesToneMap,
    ),
    (
        "psf_reinhard",
        "PSF HDR Starfield (Reinhard Tone Map)",
        GoldenScene::PsfStarfieldReinhardToneMap,
    ),
    (
        "sky_guides",
        "Equatorial Sky Grid & Orion Asterism",
        GoldenScene::EquatorialSkyGridAndAsterisms,
    ),
    (
        "fisheye_warp",
        "180° Fisheye Dome & Bourke WarpMesh",
        GoldenScene::FisheyeDomeWarpMesh,
    ),
    (
        "hud_overlay",
        "2D Crosshair & sRGB Overlay",
        GoldenScene::OverlayCrosshairAndText,
    ),
];

/// Return a human-readable version banner identifying the loaded Alestia WASM build.
#[must_use]
#[wasm_bindgen]
pub fn alestia_version() -> String {
    format!(
        "Alestia v{CRATE_VERSION} (core {}, render {}, util {})",
        alestia_core::CRATE_VERSION,
        alestia_render::CRATE_VERSION,
        alestia_util::CRATE_VERSION,
    )
}

/// Return newline-delimited `scene_id|Label` entries for all 16 `alestia-render` 3D scenes.
#[must_use]
#[wasm_bindgen]
pub fn list_3d_scenes() -> String {
    SCENE_CATALOG
        .iter()
        .map(|&(id, label, _)| format!("{id}|{label}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Render a named `alestia-render` 3D scene into a tightly packed `RGBA8` pixel buffer.
///
/// Dimensions are clamped to `[8, 512]` to keep browser frame allocation bounded.
///
/// # Errors
/// Returns an error if `scene_id` does not match any known scene from [`list_3d_scenes`].
#[wasm_bindgen]
pub fn render_3d_scene_rgba(scene_id: &str, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let trimmed = scene_id.trim();
    let (_, _, scene) = SCENE_CATALOG
        .iter()
        .find(|&&(id, _, _)| id == trimmed)
        .ok_or_else(|| format!("Unknown 3D scene id: {trimmed:?}"))?;
    let clamped_w = width.clamp(8, MAX_WEB_VIEWPORT);
    let clamped_h = height.clamp(8, MAX_WEB_VIEWPORT);
    Ok(render_golden_scene(*scene, clamped_w, clamped_h))
}

/// Render an interactive 3D orbiting Earth + Rayleigh atmosphere halo + background starfield
/// using `alestia-render` linear-HDR shading and tone mapping into an `RGBA8` pixel buffer.
#[must_use]
#[wasm_bindgen]
#[expect(
    clippy::cast_precision_loss,
    reason = "bounded 8..=512 viewport pixel coordinates convert accurately to f32"
)]
pub fn render_interactive_orbit_rgba(
    yaw_deg: f32,
    pitch_deg: f32,
    exposure: f32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let w = width.clamp(8, MAX_WEB_VIEWPORT);
    let h = height.clamp(8, MAX_WEB_VIEWPORT);
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.clamp(-80.0, 80.0).to_radians();
    let exp = if exposure.is_finite() {
        exposure.clamp(0.2, 6.0)
    } else {
        1.2
    };

    let rot = Mat3::from_rotation_y(yaw) * Mat3::from_rotation_x(pitch);
    let light = LightSource {
        direction: (rot * Vec3::new(0.85, 0.22, 0.48)).normalize(),
        color: Vec3::splat(1.85),
        apparent_radius_rad: 0.004_65,
    };
    let material = PlanetMaterial {
        diffuse_color: Vec3::new(0.16, 0.36, 0.78),
        specular_color: Vec3::splat(0.72),
        specular_power: 28.0,
        night_light_strength: 0.9,
        cloud_opacity: 0.38,
        ..PlanetMaterial::default()
    };
    let atmo = AtmosphereParams::earth_preset();
    let cfg = HdrOutputConfig {
        srgb_rendering: true,
        tone_mapping: ToneMappingMode::Aces,
        exposure: exp,
        scene_aa_samples: 1,
        present_aa_samples: 1,
    };

    let aspect = (w as f32) / (h as f32);
    let extent = 1.32_f32;
    let atmo_ratio = atmo.outer_radius_km / atmo.planet_radius_km;
    let radius = atmo.planet_radius_km;
    let cam_z = atmo.outer_radius_km * 4.0;
    let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);

    for py in 0..h {
        let ny = extent - ((py as f32 + 0.5) / (h as f32)) * (2.0 * extent);
        for px in 0..w {
            let nx = (((px as f32 + 0.5) / (w as f32)) * 2.0 - 1.0) * extent * aspect;
            let r2 = nx * nx + ny * ny;
            let linear_rgb = if r2 <= 1.0 {
                let view_pos = Vec3::new(nx, ny, (1.0 - r2).sqrt());
                shade_orbit_planet(view_pos, rot, &material, light)
            } else if r2 <= atmo_ratio * atmo_ratio * 1.15 {
                let ray_origin = Vec3::new(nx * radius, ny * radius, cam_z);
                let sample = integrate_atmosphere_limb(
                    ray_origin,
                    -Vec3::Z,
                    light.direction,
                    light.color,
                    &atmo,
                );
                sample.in_scattered * 1.35 + background_star(px, py, yaw_deg, pitch_deg)
            } else {
                background_star(px, py, yaw_deg, pitch_deg)
            };

            let pixel = post_process_pixel(linear_rgb.extend(1.0), &cfg);
            out.extend_from_slice(&pixel);
        }
    }
    out
}

fn shade_orbit_planet(
    view_pos: Vec3,
    rot: Mat3,
    material: &PlanetMaterial,
    light: LightSource,
) -> Vec3 {
    let world_pos = rot.transpose() * view_pos;
    let continent = ((world_pos.x * 4.2).sin() * (world_pos.y * 3.7).cos()
        + (world_pos.z * 3.1).sin())
    .clamp(-1.0, 1.0);
    let is_land = continent > 0.18;
    let tex = if is_land {
        Vec3::new(0.32, 0.58, 0.28)
    } else {
        Vec3::new(0.14, 0.34, 0.76)
    };
    let spec_mask = if is_land { 0.08 } else { 0.85 };
    let night = if is_land {
        Vec3::new(1.0, 0.78, 0.32) * (0.45 + 0.55 * (world_pos.x * 11.0).sin().abs())
    } else {
        Vec3::ZERO
    };
    let cloud_phase = world_pos.y * 6.5 + (world_pos.x * 2.5).sin();
    let cloud_band = 0.5 + 0.5 * cloud_phase.cos();
    let clouds = Vec4::new(0.95, 0.96, 1.0, cloud_band * 0.55);
    let surface = shade_planet_surface(
        view_pos,
        view_pos,
        Vec3::Z,
        tex,
        spec_mask,
        night,
        clouds,
        material,
        &[light],
        &[],
        1.0,
    );
    let rim = (1.0 - view_pos.z).powf(2.6) * light.direction.dot(view_pos).max(0.05);
    surface + Vec3::new(0.18, 0.48, 0.95) * (rim * 0.65)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "angular starfield parallax offset wraps cleanly in u32 hash space"
)]
fn background_star(px: u32, py: u32, yaw_deg: f32, pitch_deg: f32) -> Vec3 {
    let sx = px.wrapping_add(((yaw_deg * 2.5) as i32).cast_unsigned());
    let sy = py.wrapping_add(((pitch_deg * 2.5) as i32).cast_unsigned());
    let mut h = sx.wrapping_mul(0x9e37_79b1) ^ sy.wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    if h.trailing_zeros() >= 10 {
        let tint = (h >> 16) & 3;
        match tint {
            0 => Vec3::new(0.85, 0.92, 1.35),
            1 => Vec3::new(1.2, 0.95, 0.65),
            _ => Vec3::splat(0.95),
        }
    } else {
        Vec3::new(0.004, 0.007, 0.014)
    }
}

/// Return the `naga`-validated WebGPU WGSL shader source for hardware-accelerated 3D orbit
/// rendering in browsers supporting `navigator.gpu`.
#[must_use]
#[wasm_bindgen]
pub fn export_webgpu_orbit_wgsl() -> String {
    WEBGPU_ORBIT_WGSL.to_owned()
}

/// Parse and validate all 17 embedded `alestia-render` WGSL shaders inside WebAssembly via `naga`.
///
/// # Errors
/// Returns an error naming the first WGSL module that fails `naga` parsing or validation.
#[wasm_bindgen]
pub fn validate_wgsl_shaders() -> Result<String, String> {
    let mut names = Vec::with_capacity(ALL_SHADERS.len());
    for &(name, source) in ALL_SHADERS {
        validate_wgsl(source).map_err(|err| format!("{name}: {err}"))?;
        names.push(name);
    }
    Ok(format!(
        "{}/{} WGSL shaders validated via naga in WASM: {}",
        names.len(),
        ALL_SHADERS.len(),
        names.join(", "),
    ))
}

/// Encode a floating-point coordinate using Alestia's 64.64 fixed-point [`R128`] Base64 codec.
#[must_use]
#[wasm_bindgen]
pub fn r128_encode_base64(value: f64) -> String {
    R128::from_f64(value).encode_base64()
}

/// Decode an [`R128`] Base64 coordinate string back into `f64`.
///
/// # Errors
/// Returns a descriptive error message when `encoded` is not a valid `R128` Base64 string.
#[wasm_bindgen]
pub fn r128_decode_base64(encoded: &str) -> Result<f64, String> {
    R128::decode_base64(encoded)
        .map(R128::to_f64)
        .ok_or_else(|| format!("Invalid R128 Base64 coordinate: {encoded:?}"))
}

/// Expand Celestia 3-letter Greek Bayer abbreviations (e.g., `"ALF Cen"` -> `"α Cen"`), one designation per line.
#[must_use]
#[wasm_bindgen]
pub fn expand_greek_bayer(input: &str) -> String {
    input
        .lines()
        .map(|line| replace_greek_letter_abbr(line.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse a `#rrggbb` or `#rrggbbaa` hexadecimal color string into normalized sRGB and RGBA summary text.
///
/// # Errors
/// Returns an error if `spec` is not a valid 6- or 8-digit hex color prefixed with `#`.
#[wasm_bindgen]
pub fn parse_color_hex(spec: &str) -> Result<String, String> {
    let color = Color::parse_hex(spec.trim())
        .ok_or_else(|| format!("Invalid hex color (expected #rrggbb or #rrggbbaa): {spec:?}"))?;
    let [red, green, blue, alpha] = color.to_rgba8();
    let linear = color.to_linear_rgba();
    Ok(format!(
        "hex=#{red:02x}{green:02x}{blue:02x}{alpha:02x} rgba8=({red}, {green}, {blue}, {alpha}) srgb=({:.4}, {:.4}, {:.4}, {:.4}) linear=({:.4}, {:.4}, {:.4}, {:.4})",
        color.red(),
        color.green(),
        color.blue(),
        color.alpha(),
        linear[0],
        linear[1],
        linear[2],
        linear[3],
    ))
}

/// Parse a Celestia catalog block (`{ Key Value ... }`) into a formatted property summary.
///
/// # Errors
/// Returns a formatted [`alestia_util::ParseError`] message if `source` is not a valid catalog hash.
#[wasm_bindgen]
pub fn parse_catalog_object(source: &str) -> Result<String, String> {
    let mut parser = Parser::from_str(source);
    let table = parser.read_hash().map_err(|err| err.to_string())?;
    let mut output = String::new();
    format_hash(&table, 0, &mut output);
    Ok(output)
}

/// Sort newline-delimited astronomical catalog names using Celestia's natural case-insensitive sort.
#[must_use]
#[wasm_bindgen]
pub fn natural_sort_lines(input: &str) -> String {
    let mut lines: Vec<&str> = input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines.sort_by(|lhs, rhs| strnatcasecmp(lhs, rhs));
    lines.join("\n")
}

fn format_hash(table: &AssociativeArray, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    for (key, value) in table.iter() {
        let _ = writeln!(out, "{pad}{key}: {}", format_value(value, indent));
    }
}

fn format_value(value: &Value, indent: usize) -> String {
    match value {
        Value::Number(num) => format!("{num}"),
        Value::String(text) => format!("{text:?}"),
        Value::Boolean(flag) => format!("{flag}"),
        Value::Array(items) => {
            let formatted: Vec<String> = items
                .iter()
                .map(|item| format_value(item, indent))
                .collect();
            format!("[{}]", formatted.join(", "))
        }
        Value::Hash(nested) => {
            let mut buf = String::from("{\n");
            format_hash(nested, indent + 2, &mut buf);
            let pad = " ".repeat(indent);
            let _ = write!(buf, "{pad}}}");
            buf
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CRATE_VERSION, alestia_version, expand_greek_bayer, export_webgpu_orbit_wgsl,
        list_3d_scenes, natural_sort_lines, parse_catalog_object, parse_color_hex,
        r128_decode_base64, r128_encode_base64, render_3d_scene_rgba,
        render_interactive_orbit_rgba, validate_wgsl_shaders,
    };

    #[test]
    fn version_banner_mentions_crate_versions() -> Result<(), String> {
        let banner = alestia_version();
        if !banner.contains(CRATE_VERSION) || !banner.contains("render") {
            return Err(format!("Unexpected version banner: {banner}"));
        }
        Ok(())
    }

    #[test]
    fn lists_and_renders_3d_scenes_and_validates_wgsl() -> Result<(), String> {
        let scenes = list_3d_scenes();
        let count = scenes.lines().count();
        if count != 16 {
            return Err(format!("Expected 16 scenes, got {count}"));
        }

        let pixels = render_3d_scene_rgba("saturn_rings", 48, 48)?;
        if pixels.len() != 48 * 48 * 4 {
            return Err(format!("Unexpected RGBA length: {}", pixels.len()));
        }
        if render_3d_scene_rgba("unknown_scene", 32, 32).is_ok() {
            return Err("Expected unknown scene id to fail".to_owned());
        }

        let orbit = render_interactive_orbit_rgba(25.0, -10.0, 1.3, 48, 36);
        let has_lit_pixel = orbit
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 40 || px[2] > 40);
        if orbit.len() != 48 * 36 * 4 || !has_lit_pixel {
            return Err("Interactive orbit frame was empty or wrong size".to_owned());
        }

        let wgsl_report = validate_wgsl_shaders()?;
        if !wgsl_report.starts_with("17/17 WGSL shaders validated") {
            return Err(format!("Unexpected WGSL report: {wgsl_report}"));
        }
        let webgpu_wgsl = export_webgpu_orbit_wgsl();
        alestia_render::validate_wgsl(&webgpu_wgsl)
            .map_err(|err| format!("WebGPU orbit WGSL invalid: {err}"))?;
        Ok(())
    }

    #[test]
    fn r128_roundtrips_and_rejects_invalid_base64() -> Result<(), String> {
        let encoded = r128_encode_base64(42.25);
        let decoded = r128_decode_base64(&encoded)?;
        if (decoded - 42.25).abs() > 1e-12 {
            return Err(format!("R128 round-trip drifted: {decoded}"));
        }
        if r128_decode_base64("!!!invalid!!!").is_ok() {
            return Err("Expected invalid Base64 input to fail".to_owned());
        }
        Ok(())
    }

    #[test]
    fn expands_greek_bayer_abbreviations() -> Result<(), String> {
        let single = expand_greek_bayer("XI12 Bar");
        if single != "ξ¹² Bar" {
            return Err(format!("Unexpected single Bayer expansion: {single}"));
        }
        let multi = expand_greek_bayer("ALF Cen\nXI12 Bar");
        if multi != "α Cen\nξ¹² Bar" {
            return Err(format!("Unexpected multiline Bayer expansion: {multi}"));
        }
        Ok(())
    }

    #[test]
    fn parses_valid_and_invalid_hex_colors() -> Result<(), String> {
        let parsed = parse_color_hex(" #1e88e5 ")?;
        if !parsed.contains("hex=#1e88e5ff") || !parsed.contains("rgba8=(30, 136, 229, 255)") {
            return Err(format!("Unexpected color summary: {parsed}"));
        }
        if parse_color_hex("not-a-color").is_ok() {
            return Err("Expected invalid color spec to fail".to_owned());
        }
        Ok(())
    }

    #[test]
    fn parses_catalog_object_with_nested_values() -> Result<(), String> {
        let sample = r#"{
            Class "planet"
            Radius 6378.137
            Oblateness true
            Color [0.4 0.6 1.0]
            Atmosphere { Height 60 }
        }"#;
        let parsed = parse_catalog_object(sample)?;
        for expected in [
            "Atmosphere: {",
            "Height: 60",
            "Class: \"planet\"",
            "Color: [0.4, 0.6, 1]",
            "Oblateness: true",
            "Radius: 6378.137",
        ] {
            if !parsed.contains(expected) {
                return Err(format!("Missing {expected:?} in parsed output:\n{parsed}"));
            }
        }
        if parse_catalog_object("{ Unterminated").is_ok() {
            return Err("Expected unterminated catalog hash to fail".to_owned());
        }
        Ok(())
    }

    #[test]
    fn natural_sorts_astronomical_lines() -> Result<(), String> {
        let sorted = natural_sort_lines("M31\n\n m2 \nM10\nM1\n");
        if sorted != "M1\nm2\nM10\nM31" {
            return Err(format!("Unexpected natural sort order: {sorted:?}"));
        }
        Ok(())
    }
}
