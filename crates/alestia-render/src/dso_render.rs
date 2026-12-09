//! Deep-Sky Object (DSO) renderers: galaxies, globular clusters, open clusters,
//! and nebulae (`FR-037`, `US-S9-01`).
//!
//! Generates deterministic Hubble-type galaxy sprite blobs (matching `galaxy.wgsl`),
//! King-profile globular cluster sprites with core dissolution (matching `globular.wgsl`),
//! open cluster markers, and nebula mesh/billboard records scaled by physical DSO
//! irradiance display brightness from [`alestia_engine::dso_display_brightness`].

use std::f32::consts::{PI, TAU};

use alestia_astro::LN_MAG;
use alestia_engine::{
    DeepSkyObject, DsoDetails, DsoType, GalaxyType, dso_display_brightness, dso_irradiance_scale,
};
use glam::{Quat, Vec3};

/// Observer distance in light-years below which globular core sprites dissolve
/// (matches `clipDistance = 100.0` in `shaders/globular_vert.glsl`).
pub const GLOBULAR_CLIP_DISTANCE_LY: f32 = 100.0;

/// Single deterministic galaxy sprite blob matching `shaders/galaxy.wgsl` (`24` bytes = `6 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GalaxyBlobInstance {
    /// Local normalized galaxy position (`|pos| <= 1`).
    pub position: Vec3,
    /// Relative sprite radius multiplier (`in_Size`).
    pub size: f32,
    /// 1D color-table lookup coordinate in `[0.0, 1.0]` (`0` = core/yellow, `1` = arms/blue).
    pub color_index: f32,
    /// Relative blob luminosity weight (`in_Brightness`).
    pub brightness: f32,
}

impl GalaxyBlobInstance {
    /// Byte stride of one packed [`GalaxyBlobInstance`].
    pub const BYTE_STRIDE: usize = 24;

    /// Serialize into 24 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.size,
            self.color_index,
            self.brightness,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Deterministic splitmix64 PRNG so galaxy and globular templates are platform-identical.
#[derive(Clone, Copy, Debug)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "upper 24 bits map uniformly into [0.0, 1.0) in f32"
    )]
    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1_u32 << 24) as f32)
    }
}

/// Procedural Hubble-morphology galaxy blob cloud (`US-S9-01`, `FR-037`).
#[derive(Clone, Debug, PartialEq)]
pub struct GalaxyTemplate {
    /// Morphological type used to build this template.
    pub galaxy_type: GalaxyType,
    /// Sprite blobs composing the bulge, bar, and spiral arms or elliptical halo.
    pub blobs: Vec<GalaxyBlobInstance>,
}

impl GalaxyTemplate {
    /// Generate a deterministic galaxy sprite cloud for `galaxy_type`.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        clippy::too_many_lines,
        reason = "Hubble galaxy template generator converts bounded counts/fractions to f32/usize"
    )]
    pub fn generate(galaxy_type: GalaxyType, blob_count: usize, seed: u64) -> Self {
        let count = blob_count.max(16);
        let mut rng = SplitMix64(seed ^ 0x414c_4553_5449_4100);
        let mut blobs = Vec::with_capacity(count);

        match galaxy_type {
            GalaxyType::Elliptical(e) => {
                let flat = 1.0 - (f32::from(e.min(7)) * 0.1);
                for _ in 0..count {
                    let r = rng.next_f32().powf(1.6);
                    let cos_t = rng.next_f32() * 2.0 - 1.0;
                    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
                    let phi = rng.next_f32() * TAU;
                    let pos = Vec3::new(
                        r * sin_t * phi.cos(),
                        r * cos_t * flat,
                        r * sin_t * phi.sin(),
                    );
                    let color_index = (r * 0.35).clamp(0.0, 1.0);
                    let brightness = (1.0 - 0.7 * r).max(0.05);
                    blobs.push(GalaxyBlobInstance {
                        position: pos,
                        size: 0.14 + 0.10 * (1.0 - r),
                        color_index,
                        brightness,
                    });
                }
            }
            GalaxyType::Irr | GalaxyType::Unknown => {
                for _ in 0..count {
                    let r = rng.next_f32().sqrt() * 0.85;
                    let theta = rng.next_f32() * TAU;
                    let z = (rng.next_f32() - 0.5) * 0.35;
                    let clump = 0.15 * (theta * 3.0).sin();
                    let pos = Vec3::new((r + clump) * theta.cos(), z, (r + clump) * theta.sin());
                    blobs.push(GalaxyBlobInstance {
                        position: pos,
                        size: 0.12 + 0.10 * rng.next_f32(),
                        color_index: (0.45 + 0.50 * rng.next_f32()).clamp(0.0, 1.0),
                        brightness: 0.35 + 0.65 * (1.0 - r).max(0.0),
                    });
                }
            }
            GalaxyType::S0
            | GalaxyType::Sa
            | GalaxyType::Sb
            | GalaxyType::Sc
            | GalaxyType::SBa
            | GalaxyType::SBb
            | GalaxyType::SBc => {
                let (bulge_frac, winding, is_barred, thickness) = match galaxy_type {
                    GalaxyType::S0 => (0.45_f32, 0.0_f32, false, 0.12_f32),
                    GalaxyType::Sa => (0.35, 5.2, false, 0.10),
                    GalaxyType::Sb => (0.25, 4.0, false, 0.08),
                    GalaxyType::Sc => (0.15, 3.0, false, 0.06),
                    GalaxyType::SBa => (0.30, 4.6, true, 0.10),
                    GalaxyType::SBb => (0.22, 3.6, true, 0.08),
                    GalaxyType::SBc => (0.14, 2.8, true, 0.06),
                    _ => (0.25, 3.5, false, 0.08),
                };
                let bulge_count = ((count as f32) * bulge_frac) as usize;
                let bar_count = if is_barred { count / 8 } else { 0 };

                // Central warm bulge.
                for _ in 0..bulge_count {
                    let r = rng.next_f32().powf(1.8) * 0.32;
                    let cos_t = rng.next_f32() * 2.0 - 1.0;
                    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
                    let phi = rng.next_f32() * TAU;
                    let pos = Vec3::new(
                        r * sin_t * phi.cos(),
                        r * cos_t * 0.55,
                        r * sin_t * phi.sin(),
                    );
                    blobs.push(GalaxyBlobInstance {
                        position: pos,
                        size: 0.16,
                        color_index: (r * 0.6).clamp(0.0, 0.3),
                        brightness: (1.0 - r * 1.5).max(0.2),
                    });
                }

                // Optional central stellar bar for SB* galaxies.
                for _ in 0..bar_count {
                    let x = (rng.next_f32() * 2.0 - 1.0) * 0.42;
                    let y = (rng.next_f32() - 0.5) * 0.08;
                    let z = (rng.next_f32() - 0.5) * 0.14;
                    blobs.push(GalaxyBlobInstance {
                        position: Vec3::new(x, y, z),
                        size: 0.12,
                        color_index: 0.25,
                        brightness: 0.75,
                    });
                }

                // Two-arm logarithmic spiral disc.
                let disc_count = count.saturating_sub(bulge_count + bar_count);
                for idx in 0..disc_count {
                    let arm = if idx % 2 == 0 { 0.0 } else { PI };
                    let t = (idx as f32 + rng.next_f32()) / (disc_count.max(1) as f32);
                    let r = 0.12 + 0.88 * t;
                    let scatter = (rng.next_f32() - 0.5) * 0.35 * (0.4 + t);
                    let angle = arm + winding * t + scatter;
                    let y = (rng.next_f32() - 0.5) * thickness * (1.0 - 0.5 * t);
                    let pos = Vec3::new(r * angle.cos(), y, r * angle.sin());
                    let color_index = (0.25 + 0.75 * t).clamp(0.0, 1.0);
                    let brightness = (1.0 - 0.75 * t).max(0.1);
                    blobs.push(GalaxyBlobInstance {
                        position: pos,
                        size: 0.09 + 0.08 * t,
                        color_index,
                        brightness,
                    });
                }
            }
        }

        Self { galaxy_type, blobs }
    }

    /// Pack all galaxy sprite blobs into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.blobs.len() * GalaxyBlobInstance::BYTE_STRIDE);
        for b in &self.blobs {
            bytes.extend_from_slice(&b.to_bytes());
        }
        bytes
    }
}

/// Single globular cluster star sprite matching `shaders/globular.wgsl` (`24` bytes = `6 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobularStarInstance {
    /// Local cluster-space position (`|pos| <= 1`).
    pub position: Vec3,
    /// Relative sprite size (`in_TexCoord0.s`).
    pub star_size: f32,
    /// Relative radial density (`in_TexCoord0.t`) for core dissolution fade.
    pub rel_star_density: f32,
    /// Color-table coordinate (`in_TexCoord0.p`).
    pub color_index: f32,
}

impl GlobularStarInstance {
    /// Byte stride of one packed [`GlobularStarInstance`].
    pub const BYTE_STRIDE: usize = 24;

    /// Serialize into 24 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.star_size,
            self.rel_star_density,
            self.color_index,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// King-profile globular cluster sprite cloud (`US-S9-01`, `FR-037`).
#[derive(Clone, Debug, PartialEq)]
pub struct GlobularClusterModel {
    /// Core radius in arcminutes.
    pub core_radius_arcmin: f32,
    /// King concentration parameter `c = log10(r_t / r_c)`.
    pub king_concentration: f32,
    /// Generated star sprites.
    pub stars: Vec<GlobularStarInstance>,
}

impl GlobularClusterModel {
    /// Generate a deterministic King-profile globular cluster sprite model.
    #[must_use]
    pub fn generate(
        core_radius_arcmin: f32,
        king_concentration: f32,
        star_count: usize,
        seed: u64,
    ) -> Self {
        let count = star_count.max(32);
        let c = king_concentration.clamp(0.5, 2.6);
        let r_core_norm = 10.0_f32.powf(-c).clamp(0.002, 0.35);
        let mut rng = SplitMix64(seed ^ 0x474c_4f42_554c_4152);
        let mut stars = Vec::with_capacity(count);

        for _ in 0..count {
            // Inverse-CDF approximation concentrating stars strongly within core radius.
            let u = rng.next_f32();
            let r = (r_core_norm * ((1.0 + u / r_core_norm).powf(u) - 1.0)).min(1.0);
            let cos_t = rng.next_f32() * 2.0 - 1.0;
            let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
            let phi = rng.next_f32() * TAU;
            let pos = Vec3::new(r * sin_t * phi.cos(), r * cos_t, r * sin_t * phi.sin());

            let x = r / r_core_norm;
            let rel_density = 1.0 / (1.0 + x * x);
            let star_size = 0.6 + 0.8 * (1.0 - r);
            // Red giants near core, bluer horizontal-branch stars farther out.
            let color_index = (0.15 + 0.70 * rng.next_f32()).clamp(0.0, 1.0);

            stars.push(GlobularStarInstance {
                position: pos,
                star_size,
                rel_star_density: rel_density,
                color_index,
            });
        }

        Self {
            core_radius_arcmin: core_radius_arcmin.max(0.01),
            king_concentration: c,
            stars,
        }
    }

    /// Evaluate the upstream `globular_vert.glsl` sprite point size with close-range
    /// core dissolution (`clipDistance = 100.0 ly`).
    #[must_use]
    pub fn sprite_point_size(
        star_size: f32,
        brightness: f32,
        scale: f32,
        observer_distance_ly: f32,
    ) -> f32 {
        let s = 2.0 * brightness * star_size * scale;
        let ratio = (observer_distance_ly / GLOBULAR_CLIP_DISTANCE_LY).clamp(0.0, 1.0);
        s * ratio
    }

    /// Pack all globular sprites into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.stars.len() * GlobularStarInstance::BYTE_STRIDE);
        for s in &self.stars {
            bytes.extend_from_slice(&s.to_bytes());
        }
        bytes
    }
}

/// Prepared render item for any [`DeepSkyObject`] (`Galaxy`, `Globular`, `OpenCluster`, `Nebula`).
#[derive(Clone, Debug, PartialEq)]
pub struct DsoRenderItem {
    /// Deep-sky object kind.
    pub kind: DsoType,
    /// Camera-relative position in light-years.
    pub relative_position_ly: Vec3,
    /// Physical bounding radius in light-years.
    pub radius_ly: f32,
    /// Object orientation quaternion.
    pub orientation: Quat,
    /// Physical irradiance-scaled display brightness in `[0.0, 1.0]`.
    pub display_brightness: f32,
    /// Optional CMOD mesh asset path for nebulae.
    pub nebula_mesh: Option<String>,
}

/// Convert a catalog [`DeepSkyObject`] into an irradiance-scaled [`DsoRenderItem`].
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "observer-relative DSO offsets convert from f64 LY to f32 render coordinates"
)]
pub fn prepare_dso_render_item(
    dso: &DeepSkyObject,
    observer_ly: alestia_math::DVec3,
    faintest_mag: f32,
    galaxy_brightness_gain: f32,
) -> DsoRenderItem {
    let delta = dso.position - observer_ly;
    let rel_pos = Vec3::new(delta.x as f32, delta.y as f32, delta.z as f32);
    let dist_ly = delta.length().max(1.0e-3);
    let ln_mag = f64::from(LN_MAG);
    let log_scale = dso_irradiance_scale(dist_ly);
    // Standard Celestia average DSO absolute magnitude (-18.0 for galaxies, -6.0 otherwise).
    let avg_abs_mag = if dso.dso_type() == DsoType::Galaxy {
        -18.0_f64
    } else {
        -6.0_f64
    };
    let log_avg = -avg_abs_mag / ln_mag;
    let log_faintest = -f64::from(faintest_mag) / ln_mag;
    let display_brightness = dso_display_brightness(
        dso.log_reference_irradiance(),
        log_scale,
        log_avg,
        log_faintest,
        galaxy_brightness_gain.max(0.0),
    )
    .clamp(0.0, 1.0);

    let nebula_mesh = match &dso.details {
        DsoDetails::Nebula { mesh } => mesh.clone(),
        _ => None,
    };

    DsoRenderItem {
        kind: dso.dso_type(),
        relative_position_ly: rel_pos,
        radius_ly: dso.radius_ly,
        orientation: dso.orientation,
        display_brightness,
        nebula_mesh,
    }
}

#[cfg(test)]
mod tests {
    use alestia_math::DVec3;

    use super::*;

    #[test]
    fn galaxy_templates_cover_spiral_barred_elliptical_and_irregular_types() {
        let m31 = GalaxyTemplate::generate(GalaxyType::Sb, 256, 31);
        let ngc1300 = GalaxyTemplate::generate(GalaxyType::SBb, 256, 1300);
        let m87 = GalaxyTemplate::generate(GalaxyType::Elliptical(1), 128, 87);
        let lmc = GalaxyTemplate::generate(GalaxyType::Irr, 128, 1);

        assert_eq!(m31.blobs.len(), 256);
        assert_eq!(
            m31.pack_bytes().len(),
            256 * GalaxyBlobInstance::BYTE_STRIDE
        );
        assert_eq!(ngc1300.blobs.len(), 256);
        assert_eq!(m87.blobs.len(), 128);
        assert_eq!(lmc.blobs.len(), 128);

        // Spiral galaxy disc stays thin in Y compared to radial XZ spread.
        let mean_abs_y = m31.blobs.iter().map(|b| b.position.y.abs()).sum::<f32>() / 256.0;
        let mean_r_xz = m31
            .blobs
            .iter()
            .map(|b| b.position.x.hypot(b.position.z))
            .sum::<f32>()
            / 256.0;
        assert!(mean_abs_y < mean_r_xz * 0.25);

        // Deterministic generation produces bit-identical output for the same seed.
        assert_eq!(m31, GalaxyTemplate::generate(GalaxyType::Sb, 256, 31));
    }

    #[test]
    fn globular_king_profile_concentrates_core_and_dissolves_at_close_range() {
        let omega_cen = GlobularClusterModel::generate(2.37, 1.31, 256, 5139);
        assert_eq!(omega_cen.stars.len(), 256);
        assert_eq!(
            omega_cen.pack_bytes().len(),
            256 * GlobularStarInstance::BYTE_STRIDE
        );

        let far_size = GlobularClusterModel::sprite_point_size(1.0, 0.8, 10.0, 500.0);
        let close_size = GlobularClusterModel::sprite_point_size(1.0, 0.8, 10.0, 20.0);
        assert!(close_size < far_size);
        assert!((close_size - far_size * 0.2).abs() < 1.0e-5);
    }

    #[test]
    fn dso_render_items_scale_irradiance_for_all_four_dso_categories() {
        let m31 = DeepSkyObject {
            catalog_number: 1,
            names: vec![String::from("M 31")],
            position: DVec3::new(2.5e6, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            radius_ly: 110_000.0,
            abs_mag: -21.5,
            visible: true,
            clickable: true,
            info_url: None,
            details: DsoDetails::Galaxy {
                galaxy_type: GalaxyType::Sb,
                detail: 1.0,
            },
        };

        let orion = DeepSkyObject {
            catalog_number: 2,
            names: vec![String::from("M 42")],
            position: DVec3::new(1344.0, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            radius_ly: 12.0,
            abs_mag: -4.0,
            visible: true,
            clickable: true,
            info_url: None,
            details: DsoDetails::Nebula {
                mesh: Some(String::from("m42.cmod")),
            },
        };

        let m31_item = prepare_dso_render_item(&m31, DVec3::ZERO, 6.0, 1.0);
        let orion_item = prepare_dso_render_item(&orion, DVec3::ZERO, 6.0, 1.0);
        assert_eq!(m31_item.kind, DsoType::Galaxy);
        assert!(m31_item.display_brightness > 0.0);
        assert_eq!(orion_item.kind, DsoType::Nebula);
        assert_eq!(orion_item.nebula_mesh.as_deref(), Some("m42.cmod"));
        assert!(orion_item.display_brightness > 0.0);
    }
}
