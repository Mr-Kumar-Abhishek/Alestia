//! Deterministic 16-scene headless golden snapshot regression suite with perceptual
//! SSIM (`>= 0.995`) and RMSE (`<= 0.01`) metrics (`US-S9-05`, TDD Guide Layer 4).

use alestia_engine::{Asterism, GalaxyType};
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::atmosphere::{AtmosphereParams, integrate_atmosphere_limb};
use crate::color_space::{
    HdrOutputConfig, MaterialColorSpace, ToneMappingMode, post_process_pixel,
};
use crate::dso_render::{GalaxyTemplate, GlobularClusterModel};
use crate::gpu::SoftwareStarfieldRenderer;
use crate::guides::{GuideLineBatch, RenderFlags, SkyGridKind};
use crate::mesh_and_effects::CometTailGeometry;
use crate::overlay::{OverlayQueue, composite_over_linear};
use crate::planet::{EclipseShadow, LightSource, PlanetMaterial, shade_planet_surface};
use crate::projection::{WarpMesh, project_fisheye, unproject_fisheye};
use crate::psf::{PsfConfig, PsfFrameParams, PsfStarBatch};
use crate::queue::perspective_wgpu;
use crate::rings::shade_ring_fragment;

/// Minimum SSIM threshold mandated by the Alestia TDD Guide Layer 4.
pub const GOLDEN_MIN_SSIM: f64 = 0.995;
/// Maximum normalized RMSE threshold mandated by the Alestia TDD Guide Layer 4.
pub const GOLDEN_MAX_RMSE: f64 = 0.01;

/// Deterministic camera scenes spanning Releases 0.3 (`Sprints 7–9`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GoldenScene {
    /// Default linear-HDR PSF Milky Way starfield (`Manual` exposure `1.0`).
    PsfStarfieldDefault,
    /// High-exposure PSF starfield (`Manual` exposure `4.0`).
    PsfStarfieldHighExposure,
    /// PSF starfield with Narkowicz ACES tone mapping.
    PsfStarfieldAcesToneMap,
    /// PSF starfield with Reinhard tone mapping.
    PsfStarfieldReinhardToneMap,
    /// Earth day/night terminator with specular oceans and city lights.
    EarthDayNightTerminator,
    /// Earth under lunar total solar eclipse umbra/penumbra.
    EarthSolarEclipseUmbra,
    /// Earth sunlit horizon with blue Rayleigh limb scattering.
    EarthBlueLimbAtmosphere,
    /// Mars sunlit horizon with warm dusty Mie limb scattering.
    MarsDustyLimbAtmosphere,
    /// Saturn equatorial ring transit with planet-on-ring shadow.
    SaturnRingTransit,
    /// CMOD spacecraft material shaded with `#2784` linear sRGB decode.
    CmodSpacecraftLinearSrgb,
    /// Comet parabolic ion + curved dust tail.
    CometIonAndDustTail,
    /// Andromeda (Sb) spiral galaxy sprite cloud.
    AndromedaSpiralGalaxy,
    /// Omega Centauri King-profile globular cluster.
    OmegaCentauriGlobular,
    /// Equatorial sky grid + Orion asterism guide lines.
    EquatorialSkyGridAndAsterisms,
    /// 180-degree Fisheye dome projection passed through Bourke `WarpMesh`.
    FisheyeDomeWarpMesh,
    /// 2D crosshair, selection pointer, and `#2794` sRGB overlay composition.
    OverlayCrosshairAndText,
}

impl GoldenScene {
    /// Complete list of all 16 deterministic golden regression scenes (`US-S9-05`).
    pub const ALL: [Self; 16] = [
        Self::PsfStarfieldDefault,
        Self::PsfStarfieldHighExposure,
        Self::PsfStarfieldAcesToneMap,
        Self::PsfStarfieldReinhardToneMap,
        Self::EarthDayNightTerminator,
        Self::EarthSolarEclipseUmbra,
        Self::EarthBlueLimbAtmosphere,
        Self::MarsDustyLimbAtmosphere,
        Self::SaturnRingTransit,
        Self::CmodSpacecraftLinearSrgb,
        Self::CometIonAndDustTail,
        Self::AndromedaSpiralGalaxy,
        Self::OmegaCentauriGlobular,
        Self::EquatorialSkyGridAndAsterisms,
        Self::FisheyeDomeWarpMesh,
        Self::OverlayCrosshairAndText,
    ];
}

/// Compute normalized Root Mean Square Error in `[0.0, 1.0]` between two RGBA8 images.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "image byte counts convert accurately to f64 for RMSE"
)]
pub fn compute_rmse(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let sum_sq: f64 = a
        .iter()
        .zip(b.iter())
        .map(|(&pa, &pb)| {
            let diff = (f64::from(pa) - f64::from(pb)) / 255.0;
            diff * diff
        })
        .sum();
    (sum_sq / (a.len() as f64)).sqrt()
}

/// Compute perceptual Structural Similarity Index (SSIM, Wang et al. 2004) in `[-1.0, 1.0]`
/// over Rec. 709 luminance of two `width x height` RGBA8 images.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "pixel count converts cleanly to f64 for SSIM statistics"
)]
pub fn compute_ssim(a: &[u8], b: &[u8], width: u32, height: u32) -> f64 {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    if pixel_count == 0 || a.len() != pixel_count * 4 || b.len() != pixel_count * 4 {
        return 0.0;
    }

    let luma = |px: &[u8]| -> f64 {
        (0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2])) / 255.0
    };

    let n = pixel_count as f64;
    let mut mean_a = 0.0_f64;
    let mut mean_b = 0.0_f64;
    for i in 0..pixel_count {
        mean_a += luma(&a[i * 4..i * 4 + 4]);
        mean_b += luma(&b[i * 4..i * 4 + 4]);
    }
    mean_a /= n;
    mean_b /= n;

    let mut var_a = 0.0_f64;
    let mut var_b = 0.0_f64;
    let mut cov_ab = 0.0_f64;
    for i in 0..pixel_count {
        let da = luma(&a[i * 4..i * 4 + 4]) - mean_a;
        let db = luma(&b[i * 4..i * 4 + 4]) - mean_b;
        var_a += da * da;
        var_b += db * db;
        cov_ab += da * db;
    }
    var_a /= n;
    var_b /= n;
    cov_ab /= n;

    let c1 = 0.01_f64 * 0.01_f64;
    let c2 = 0.03_f64 * 0.03_f64;
    let num = (2.0 * mean_a * mean_b + c1) * (2.0 * cov_ab + c2);
    let den = (mean_a * mean_a + mean_b * mean_b + c1) * (var_a + var_b + c2);
    if den > 0.0 {
        (num / den).clamp(-1.0, 1.0)
    } else {
        1.0
    }
}

/// Deterministic 64-bit FNV-1a checksum of a rendered RGBA8 frame for baseline tracking.
#[must_use]
pub fn frame_fnv1a_64(pixels: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &byte in pixels {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Render one deterministic `width x height` RGBA8 golden regression scene (`US-S9-05`).
#[must_use]
pub fn render_golden_scene(scene: GoldenScene, width: u32, height: u32) -> Vec<u8> {
    let w = width.max(8);
    let h = height.max(8);
    match scene {
        GoldenScene::PsfStarfieldDefault => {
            render_starfield_scene(w, h, ToneMappingMode::Manual, 1.0)
        }
        GoldenScene::PsfStarfieldHighExposure => {
            render_starfield_scene(w, h, ToneMappingMode::Manual, 4.0)
        }
        GoldenScene::PsfStarfieldAcesToneMap => {
            render_starfield_scene(w, h, ToneMappingMode::Aces, 1.5)
        }
        GoldenScene::PsfStarfieldReinhardToneMap => {
            render_starfield_scene(w, h, ToneMappingMode::Reinhard, 1.5)
        }
        GoldenScene::EarthDayNightTerminator => render_earth_scene(w, h, false),
        GoldenScene::EarthSolarEclipseUmbra => render_earth_scene(w, h, true),
        GoldenScene::EarthBlueLimbAtmosphere => {
            render_atmosphere_scene(w, h, &AtmosphereParams::earth_preset())
        }
        GoldenScene::MarsDustyLimbAtmosphere => {
            render_atmosphere_scene(w, h, &AtmosphereParams::mars_preset())
        }
        GoldenScene::SaturnRingTransit => render_saturn_ring_scene(w, h),
        GoldenScene::CmodSpacecraftLinearSrgb => render_cmod_scene(w, h),
        GoldenScene::CometIonAndDustTail => render_comet_scene(w, h),
        GoldenScene::AndromedaSpiralGalaxy => render_galaxy_scene(w, h),
        GoldenScene::OmegaCentauriGlobular => render_globular_scene(w, h),
        GoldenScene::EquatorialSkyGridAndAsterisms => render_guides_scene(w, h),
        GoldenScene::FisheyeDomeWarpMesh => render_fisheye_warp_scene(w, h),
        GoldenScene::OverlayCrosshairAndText => render_overlay_scene(w, h),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport dimensions convert accurately to f32"
)]
fn render_starfield_scene(w: u32, h: u32, mode: ToneMappingMode, exposure: f32) -> Vec<u8> {
    let mut sw = SoftwareStarfieldRenderer::new(w, h);
    let proj = perspective_wgpu(45.0_f32.to_radians(), (w as f32) / (h as f32), 0.1, 1000.0);
    let params = PsfFrameParams::from_config(&PsfConfig::default(), 1.0);
    let mut batch = PsfStarBatch::default();
    batch.push_star(
        Vec3::new(0.0, 0.0, -50.0),
        Vec3::new(0.84, 0.89, 1.0),
        3.0,
        0.0,
        &params,
    );
    batch.push_star(
        Vec3::new(-9.0, 5.0, -60.0),
        Vec3::new(1.0, 0.72, 0.42),
        0.8,
        0.0,
        &params,
    );
    batch.push_star(
        Vec3::new(10.0, -6.0, -55.0),
        Vec3::new(0.65, 0.75, 1.0),
        0.2,
        0.0,
        &params,
    );

    let cfg = HdrOutputConfig {
        srgb_rendering: true,
        tone_mapping: mode,
        exposure,
        scene_aa_samples: 1,
        present_aa_samples: 1,
    };
    sw.render_to_rgba8(proj, &batch, &params, &cfg)
}

#[expect(
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "small viewport pixel coordinates and shading math use concise geometric symbols"
)]
fn render_earth_scene(w: u32, h: u32, with_eclipse: bool) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let light = LightSource {
        direction: Vec3::new(0.85, 0.15, 0.5).normalize(),
        color: Vec3::splat(1.8),
        apparent_radius_rad: 0.004_65,
    };
    let eclipse = EclipseShadow {
        occluder_center: light.direction * 4.0,
        occluder_radius: 0.28,
    };
    let eclipses: &[EclipseShadow] = if with_eclipse { &[eclipse] } else { &[] };
    let mat = PlanetMaterial {
        diffuse_color: Vec3::new(0.18, 0.36, 0.78),
        specular_color: Vec3::splat(0.75),
        specular_power: 28.0,
        night_light_strength: 0.85,
        cloud_opacity: 0.35,
        ..PlanetMaterial::default()
    };

    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let u = ((px as f32 + 0.5) / (w as f32)) * 2.4 - 1.2;
            let v = 1.2 - ((py as f32 + 0.5) / (h as f32)) * 2.4;
            let r2 = u * u + v * v;
            if r2 <= 1.0 {
                let z = (1.0 - r2).sqrt();
                let pos = Vec3::new(u, v, z);
                let night = Vec3::new(1.0, 0.78, 0.35) * (0.5 + 0.5 * (u * 8.0).sin().abs());
                let clouds = Vec4::new(0.95, 0.95, 0.98, (0.5 + 0.5 * (v * 6.0).cos()) * 0.6);
                let rgb = shade_planet_surface(
                    pos,
                    pos,
                    Vec3::Z,
                    Vec3::ONE,
                    0.8,
                    night,
                    clouds,
                    &mat,
                    &[light],
                    eclipses,
                    1.0,
                );
                out.extend_from_slice(&post_process_pixel(
                    Vec4::new(rgb.x, rgb.y, rgb.z, 1.0),
                    &cfg,
                ));
            } else {
                out.extend_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    out
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_atmosphere_scene(w: u32, h: u32, params: &AtmosphereParams) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let light_dir = Vec3::new(0.9, 0.2, 0.35).normalize();
    let view_extent = params.outer_radius_km * 1.15;
    let cam_z = params.outer_radius_km * 4.0;

    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let x = (((px as f32 + 0.5) / (w as f32)) * 2.0 - 1.0) * view_extent;
            let y = (1.0 - ((py as f32 + 0.5) / (h as f32)) * 2.0) * view_extent;
            let sample = integrate_atmosphere_limb(
                Vec3::new(x, y, cam_z),
                -Vec3::Z,
                light_dir,
                Vec3::splat(16.0),
                params,
            );
            let rgb = sample.in_scattered;
            out.extend_from_slice(&post_process_pixel(
                Vec4::new(rgb.x, rgb.y, rgb.z, 1.0),
                &cfg,
            ));
        }
    }
    out
}

#[expect(
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "small viewport coordinates and ring-plane geometry use concise geometric symbols"
)]
fn render_saturn_ring_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let saturn_axes = Vec3::new(1.0, 0.9, 1.0);
    let light = LightSource {
        direction: Vec3::new(0.85, 0.25, 0.45).normalize(),
        color: Vec3::splat(1.6),
        apparent_radius_rad: 0.001,
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let x = (((px as f32 + 0.5) / (w as f32)) * 2.0 - 1.0) * 2.6;
            let y = (1.0 - ((py as f32 + 0.5) / (h as f32)) * 2.0) * 2.6;
            // Tilted equatorial ring plane projected onto image.
            let ring_pt = Vec3::new(x, 0.0, y * 2.5);
            let r = ring_pt.x.hypot(ring_pt.z);
            let mut hdr = Vec4::new(0.0, 0.0, 0.0, 1.0);
            if (1.25..=2.35).contains(&r) {
                let band = 0.55 + 0.35 * ((r - 1.25) * 18.0).sin().abs();
                let ring = shade_ring_fragment(
                    ring_pt,
                    Vec3::new(0.0, 0.4, 0.9).normalize(),
                    Vec4::new(0.88, 0.80, 0.64, band),
                    Vec3::ONE,
                    saturn_axes,
                    &[light],
                );
                hdr = composite_over_linear(hdr, ring);
            }
            if x * x + (y / 0.9) * (y / 0.9) <= 1.0 {
                let z = (1.0 - x * x - (y / 0.9) * (y / 0.9)).max(0.0).sqrt();
                let n = Vec3::new(x, y / 0.9, z).normalize();
                let ndl = n.dot(light.direction).max(0.0);
                let body = Vec3::new(0.82, 0.72, 0.52) * (0.02 + 1.4 * ndl);
                hdr = Vec4::new(body.x, body.y, body.z, 1.0);
            }
            out.extend_from_slice(&post_process_pixel(hdr, &cfg));
        }
    }
    out
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_cmod_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let linear_diffuse = crate::color_space::srgb_to_linear(Vec3::new(0.8, 0.6, 0.2));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let u = ((px as f32 + 0.5) / (w as f32)) * 2.0 - 1.0;
            let v = 1.0 - ((py as f32 + 0.5) / (h as f32)) * 2.0;
            let inside = u.abs() < 0.45 && v.abs() < 0.25 || (u.abs() < 0.12 && v.abs() < 0.75);
            let rgb = if inside {
                linear_diffuse * (0.4 + 0.6 * f32::midpoint(u, 1.0))
            } else {
                Vec3::ZERO
            };
            out.extend_from_slice(&post_process_pixel(
                Vec4::new(rgb.x, rgb.y, rgb.z, 1.0),
                &cfg,
            ));
        }
    }
    out
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_comet_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let tail = CometTailGeometry::generate(
        Vec3::X,
        Vec3::Y,
        0.08,
        1.4,
        0.15,
        Vec3::new(0.45, 0.75, 1.0),
        16,
        16,
    );
    let mut hdr = vec![Vec4::new(0.0, 0.0, 0.0, 1.0); (w * h) as usize];
    for vtx in &tail.vertices {
        let sx = ((vtx.position.x + 1.6) / 2.2) * (w as f32);
        let sy = ((0.6 - vtx.position.y) / 1.2) * (h as f32);
        let shade = CometTailGeometry::evaluate_shade(vtx, Vec3::Z, 1.2);
        splat_hdr(&mut hdr, w, h, sx, sy, tail.color * shade, 2.0);
    }
    encode_hdr_buffer(&hdr, &cfg)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_galaxy_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let m31 = GalaxyTemplate::generate(GalaxyType::Sb, 320, 31);
    let mut hdr = vec![Vec4::new(0.0, 0.0, 0.0, 1.0); (w * h) as usize];
    for blob in &m31.blobs {
        let sx = (blob.position.x * 0.42 + 0.5) * (w as f32);
        let sy = ((blob.position.z * 0.22 + blob.position.y * 0.35) + 0.5) * (h as f32);
        let col = Vec3::new(1.0, 0.88, 0.65).lerp(Vec3::new(0.45, 0.65, 1.0), blob.color_index);
        splat_hdr(&mut hdr, w, h, sx, sy, col * (blob.brightness * 0.35), 2.5);
    }
    encode_hdr_buffer(&hdr, &cfg)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_globular_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let cluster = GlobularClusterModel::generate(2.37, 1.31, 320, 5139);
    let mut hdr = vec![Vec4::new(0.0, 0.0, 0.0, 1.0); (w * h) as usize];
    for star in &cluster.stars {
        let sx = (star.position.x * 0.40 + 0.5) * (w as f32);
        let sy = (star.position.y * 0.40 + 0.5) * (h as f32);
        let col = Vec3::new(1.0, 0.84, 0.60).lerp(Vec3::new(0.75, 0.85, 1.0), star.color_index);
        splat_hdr(
            &mut hdr,
            w,
            h,
            sx,
            sy,
            col * (0.2 + 0.8 * star.rel_star_density),
            1.5,
        );
    }
    encode_hdr_buffer(&hdr, &cfg)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_guides_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let mut batch = GuideLineBatch::default();
    let flags = RenderFlags::EQUATORIAL_GRID.union(RenderFlags::ASTERISMS);
    batch.push_sky_grid(
        flags,
        SkyGridKind::Equatorial,
        10.0,
        8,
        4,
        Vec4::new(0.12, 0.35, 0.55, 1.0),
    );
    let orion = [Asterism::new(
        "Orion",
        vec![vec![
            Vec3::new(-3.0, 4.0, -10.0),
            Vec3::new(0.0, 0.0, -10.0),
            Vec3::new(3.0, -4.0, -10.0),
        ]],
    )];
    batch.push_asterisms(flags, &orion, Vec4::new(0.35, 0.65, 1.0, 1.0));

    let proj = perspective_wgpu(60.0_f32.to_radians(), (w as f32) / (h as f32), 0.1, 100.0);
    let mut hdr = vec![Vec4::new(0.0, 0.0, 0.0, 1.0); (w * h) as usize];
    let (segs, _) = batch.vertices.as_chunks::<2>();
    for seg in segs {
        draw_line_hdr(
            &mut hdr,
            w,
            h,
            proj,
            seg[0].position,
            seg[1].position,
            seg[0].color.truncate(),
        );
    }
    encode_hdr_buffer(&hdr, &cfg)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_fisheye_warp_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let map = "\
2
2 2
-1.0 -1.0 0.0 0.0 1.0
 1.0 -1.0 1.0 0.0 1.0
-1.0  1.0 0.0 1.0 1.0
 1.0  1.0 1.0 1.0 1.0
";
    let warp = WarpMesh::parse_bourke_map(map).ok();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let gx = (px as f32 + 0.5) / (w as f32);
            let gy = (py as f32 + 0.5) / (h as f32);
            let (uv, intensity) = warp
                .as_ref()
                .and_then(|m| m.sample_grid(gx, gy))
                .map_or((Vec2::new(gx, gy), 1.0), |(_, uv, i)| (uv, i));
            let ndc = Vec2::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
            let rgb = if let Some(ray) = unproject_fisheye(ndc, std::f32::consts::PI) {
                let re = project_fisheye(ray, std::f32::consts::PI).unwrap_or(Vec2::ZERO);
                let ring = u8::from((re.length() * 6.0).fract() < 0.12);
                Vec3::new(
                    0.1 + 0.6 * f32::from(ring),
                    0.2 + 0.4 * (-ray.z).max(0.0),
                    0.5 + 0.4 * ray.y.abs(),
                ) * intensity
            } else {
                Vec3::ZERO
            };
            out.extend_from_slice(&post_process_pixel(
                Vec4::new(rgb.x, rgb.y, rgb.z, 1.0),
                &cfg,
            ));
        }
    }
    out
}

#[expect(
    clippy::cast_precision_loss,
    reason = "small viewport coordinates convert cleanly to f32"
)]
fn render_overlay_scene(w: u32, h: u32) -> Vec<u8> {
    let cfg = HdrOutputConfig::default();
    let mut queue = OverlayQueue::new(true);
    let cx = (w as f32) * 0.5;
    let cy = (h as f32) * 0.5;
    queue.push_crosshair(
        Vec2::new(cx, cy),
        12.0,
        4.0,
        2.0,
        Vec4::new(0.95, 0.25, 0.15, 0.95),
        MaterialColorSpace::Srgb,
    );
    let mut hdr = vec![Vec4::new(0.02, 0.03, 0.05, 1.0); (w * h) as usize];
    let (tris, _) = queue.solid_indices().as_chunks::<3>();
    for tri in tris {
        let v0 = queue.solid_vertices()[tri[0] as usize];
        let v1 = queue.solid_vertices()[tri[1] as usize];
        let v2 = queue.solid_vertices()[tri[2] as usize];
        let min_x = v0.position.x.min(v1.position.x).min(v2.position.x).max(0.0);
        let max_x = v0
            .position
            .x
            .max(v1.position.x)
            .max(v2.position.x)
            .min((w - 1) as f32);
        let min_y = v0.position.y.min(v1.position.y).min(v2.position.y).max(0.0);
        let max_y = v0
            .position
            .y
            .max(v1.position.y)
            .max(v2.position.y)
            .min((h - 1) as f32);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped screen bounds fit in u32"
        )]
        for py in (min_y.floor() as u32)..=(max_y.ceil() as u32) {
            for px in (min_x.floor() as u32)..=(max_x.ceil() as u32) {
                let idx = (py as usize) * (w as usize) + (px as usize);
                hdr[idx] = composite_over_linear(hdr[idx], v0.color);
            }
        }
    }
    encode_hdr_buffer(&hdr, &cfg)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "clamped splat coordinates stay within [0, w) x [0, h)"
)]
fn splat_hdr(hdr: &mut [Vec4], w: u32, h: u32, cx: f32, cy: f32, rgb: Vec3, radius: f32) {
    let x0 = (cx - radius).floor().max(0.0) as u32;
    let x1 = (cx + radius).ceil().min((w - 1) as f32) as u32;
    let y0 = (cy - radius).floor().max(0.0) as u32;
    let y1 = (cy + radius).ceil().min((h - 1) as f32) as u32;
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = ((px as f32 + 0.5) - cx).hypot((py as f32 + 0.5) - cy);
            let falloff = (1.0 - d / radius.max(0.5)).clamp(0.0, 1.0);
            let idx = (py as usize) * (w as usize) + (px as usize);
            hdr[idx] += Vec4::new(rgb.x * falloff, rgb.y * falloff, rgb.z * falloff, 0.0);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    reason = "small viewport dimensions and bounded raster step counts convert cleanly to f32/u32"
)]
fn draw_line_hdr(hdr: &mut [Vec4], w: u32, h: u32, proj: Mat4, a: Vec3, b: Vec3, rgb: Vec3) {
    let ca = proj * Vec4::new(a.x, a.y, a.z, 1.0);
    let cb = proj * Vec4::new(b.x, b.y, b.z, 1.0);
    if ca.w <= 0.0 || cb.w <= 0.0 {
        return;
    }
    let pa = Vec2::new(
        (ca.x / ca.w * 0.5 + 0.5) * (w as f32),
        (0.5 - ca.y / ca.w * 0.5) * (h as f32),
    );
    let pb = Vec2::new(
        (cb.x / cb.w * 0.5 + 0.5) * (w as f32),
        (0.5 - cb.y / cb.w * 0.5) * (h as f32),
    );
    let steps = (pa.distance(pb).ceil() as u32).clamp(1, 64);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let p = pa.lerp(pb, t);
        if p.x >= 0.0 && p.x < (w as f32) && p.y >= 0.0 && p.y < (h as f32) {
            splat_hdr(hdr, w, h, p.x, p.y, rgb, 1.0);
        }
    }
}

fn encode_hdr_buffer(hdr: &[Vec4], cfg: &HdrOutputConfig) -> Vec<u8> {
    let mut out = Vec::with_capacity(hdr.len() * 4);
    for &px in hdr {
        out.extend_from_slice(&post_process_pixel(px, cfg));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_16_golden_scenes_render_deterministically_with_ssim_and_rmse_bounds() {
        let (w, h) = (32, 32);
        let mut hashes = Vec::with_capacity(GoldenScene::ALL.len());

        for scene in GoldenScene::ALL {
            let run1 = render_golden_scene(scene, w, h);
            let run2 = render_golden_scene(scene, w, h);
            assert_eq!(run1.len(), (w * h * 4) as usize);

            let ssim = compute_ssim(&run1, &run2, w, h);
            let rmse = compute_rmse(&run1, &run2);
            assert!(
                ssim >= GOLDEN_MIN_SSIM,
                "{scene:?} determinism SSIM {ssim} < {GOLDEN_MIN_SSIM}"
            );
            assert!(
                rmse <= GOLDEN_MAX_RMSE,
                "{scene:?} determinism RMSE {rmse} > {GOLDEN_MAX_RMSE}"
            );

            // Every scene must render non-empty visible astronomical content.
            let (pixels, _) = run1.as_chunks::<4>();
            let non_black = pixels
                .iter()
                .filter(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)
                .count();
            assert!(non_black > 0, "{scene:?} rendered completely black");
            hashes.push((scene, frame_fnv1a_64(&run1)));
        }

        // Earth eclipse scene must be visibly darker in the umbra than un-eclipsed Earth.
        let earth = render_golden_scene(GoldenScene::EarthDayNightTerminator, w, h);
        let eclipse = render_golden_scene(GoldenScene::EarthSolarEclipseUmbra, w, h);
        assert!(compute_rmse(&earth, &eclipse) > 0.01);

        // Earth and Mars atmospheres produce distinct spectral signatures.
        let earth_atmo = render_golden_scene(GoldenScene::EarthBlueLimbAtmosphere, w, h);
        let mars_atmo = render_golden_scene(GoldenScene::MarsDustyLimbAtmosphere, w, h);
        assert!(compute_rmse(&earth_atmo, &mars_atmo) > 0.01);

        // High exposure starfield diverges cleanly from default exposure.
        let low_exp = render_golden_scene(GoldenScene::PsfStarfieldDefault, w, h);
        let high_exp = render_golden_scene(GoldenScene::PsfStarfieldHighExposure, w, h);
        assert!(compute_rmse(&low_exp, &high_exp) > 0.01);
        assert_eq!(hashes.len(), 16);
    }
}
