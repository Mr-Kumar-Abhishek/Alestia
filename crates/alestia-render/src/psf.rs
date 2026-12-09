//! Irradiance-based Point Spread Function (PSF) star rendering math (`FR-033`, `#2781`).
//!
//! Direct Rust port of Celestia v1.7.0 `src/celengine/pointstarrenderer.{h,cpp}`,
//! `src/celengine/psfstarvertexbuffer.{h,cpp}`, and `test/unit/psf_test.cpp`,
//! including Greg Spencer et al. (1995) photopic eye-PSF evaluation, green-channel
//! normalization, dim soft-clipping, resolved-disc fade, and legacy point-style response.

use std::f32::consts::PI;

use alestia_astro::{LN_MAG, mag_to_irradiance};
use alestia_engine::{SpectralClass, VisibleStar};
use glam::Vec3;

/// Maximum rendering distance for point stars in light-years.
pub const STAR_DISTANCE_LIMIT: f32 = 1.0e6;
/// Base star disc diameter in logical 96-DPI pixels.
pub const BASE_STAR_DISC_SIZE: f32 = 5.0;
/// Maximum scaled-disc star diameter multiplier.
pub const MAX_SCALED_DISC_STAR_SIZE: f32 = 8.0;
/// Maximum glare halo opacity for legacy point stars.
pub const GLARE_OPACITY: f32 = 0.65;
/// Default PSF saturation floor used by [`psf_green_normalization`].
pub const PSF_SATURATION_LIMIT: f32 = 0.1;

/// Star rendering style matching Celestia's `StarStyle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StarStyle {
    /// Anti-aliased fuzzy discs with glare halo.
    FuzzyPoints,
    /// Crisp point sprites.
    Points,
    /// Apparent-magnitude scaled discs.
    ScaledDiscs,
    /// Physical irradiance + Spencer (1995) eye-PSF linear-HDR rendering.
    #[default]
    PointSpreadFunction,
}

/// User-facing PSF star rendering configuration (mirrors `StarRenderConfig`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PsfConfig {
    /// Point-mode cone radius in 96-DPI logical pixels (`1.0..=10.0`, default `1.5`).
    pub point_radius: f32,
    /// Physical-to-logical DPI scale (`>= 0.5`, default `1.0`).
    pub point_scale: f32,
    /// Spencer eye-PSF cutoff optimization (`0.05..=1.0`, default `0.1`).
    pub optimization: f32,
    /// Optional per-star irradiance ceiling (`0.0` disables soft-capping, default `500.0`).
    pub max_irradiance: f32,
    /// Dim-star soft-clip gate factor (`1.0..=100.0`, default `10.0`).
    pub dim_clip_factor: f32,
    /// Per-star irradiance exposure multiplier (`1e-3..=1e6`, default `20.0`).
    pub exposure: f32,
    /// Whether the target framebuffer uses sRGB transfer encoding.
    pub srgb_rendering: bool,
    /// Maximum hardware point-sprite size before spilling glow quads to billboard batch.
    pub max_point_size: f32,
}

impl Default for PsfConfig {
    fn default() -> Self {
        Self {
            point_radius: 1.5,
            point_scale: 1.0,
            optimization: 0.1,
            max_irradiance: 500.0,
            dim_clip_factor: 10.0,
            exposure: 20.0,
            srgb_rendering: true,
            max_point_size: 256.0,
        }
    }
}

/// Precomputed per-frame PSF constants shared across star batching and WGSL uniforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PsfFrameParams {
    /// Logical point cone radius (`r`).
    pub point_radius: f32,
    /// DPI pixel scale factor.
    pub point_scale: f32,
    /// Spencer PSF parameter `a = optimization / point_radius`.
    pub psf_a: f32,
    /// Spencer PSF parameter `b = 1.0 / (PI / point_radius - a)`.
    pub psf_b: f32,
    /// Smallest linear radiance value encodable as non-zero in the display buffer.
    pub min_vis_rad: f32,
    /// Cone peak radiance multiplier before tint normalization and dim clipping.
    pub peak_rad_scale: f32,
    /// Source-space irradiance threshold below which stars clip to zero.
    pub minimum_irradiance: f32,
    /// Dim-star soft-clip threshold in radiance space (`dim_clip_factor * min_vis_rad`).
    pub dim_gate: f32,
    /// Peak radiance above which a glow sprite exceeds `max_point_size` and uses billboards.
    pub glow_peak_large_threshold: f32,
    /// Maximum per-star glow peak (`0.0` = uncapped).
    pub max_irradiance: f32,
}

impl PsfFrameParams {
    /// Compute per-frame PSF constants from `config` and atmospheric dimming.
    #[must_use]
    pub fn from_config(config: &PsfConfig, atmosphere_brightness: f32) -> Self {
        let point_radius = config.point_radius.clamp(1.0, 10.0);
        let point_scale = config.point_scale.max(0.25);
        let optimization = config.optimization.clamp(0.05, 1.0);
        let psf_a = optimization / point_radius;
        let denom = (PI / point_radius - psf_a).max(1.0e-5);
        let psf_b = 1.0 / denom;
        let min_vis_rad = if config.srgb_rendering {
            1.0 / (255.0 * 12.92)
        } else {
            1.0 / 255.0
        };
        let dim_gate = config.dim_clip_factor.max(0.0) * min_vis_rad;
        let peak_rad_scale =
            psf_peak_radiance_scale(point_radius, config.exposure, atmosphere_brightness);
        let minimum_irradiance = psf_minimum_irradiance(peak_rad_scale, dim_gate);
        let max_unscaled_r = config.max_point_size.max(2.0) / (2.0 * point_scale);
        let glow_peak_large_threshold = (max_unscaled_r * psf_a).powf(2.5);

        Self {
            point_radius,
            point_scale,
            psf_a,
            psf_b,
            min_vis_rad,
            peak_rad_scale,
            minimum_irradiance,
            dim_gate,
            glow_peak_large_threshold,
            max_irradiance: config.max_irradiance.max(0.0),
        }
    }

    /// Serialize shader uniforms into a 32-byte little-endian GPU buffer (`8 x f32`).
    ///
    /// Matches `PsfUniforms` in `psf_star.wgsl` and `psf_glow.wgsl`.
    #[must_use]
    pub fn to_uniform_bytes(&self) -> [u8; 32] {
        let mut out = [0_u8; 32];
        let vals = [
            self.point_radius,
            self.point_scale,
            self.psf_a,
            self.psf_b,
            self.min_vis_rad,
            0.0,
            0.0,
            0.0,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Legacy point-star appearance output matching `celestia::engine::detail::LegacyPointAppearance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacyPointAppearance {
    /// Rendered star disc diameter in pixels.
    pub disc_size: f32,
    /// Star disc opacity in `[0.0, 1.0]`.
    pub alpha: f32,
    /// Glare sprite diameter in pixels (`0.0` if no glare).
    pub glare_size: f32,
    /// Glare sprite opacity in `[0.0, 1.0]`.
    pub glare_alpha: f32,
}

#[inline]
fn smooth_step(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    clamped * clamped * (3.0 - 2.0 * clamped)
}

/// Compute legacy (non-PSF) star disc size, alpha, glare size, and glare alpha.
#[must_use]
pub fn legacy_point_appearance(
    irradiance: f32,
    size: f32,
    scaled_discs: bool,
    log_exposure: f32,
    response_scale: f32,
    bias: f32,
) -> LegacyPointAppearance {
    let mut result = LegacyPointAppearance {
        disc_size: size,
        alpha: 0.0,
        glare_size: 0.0,
        glare_alpha: 0.0,
    };
    let raw_alpha = ((irradiance.ln() + log_exposure) * response_scale + bias).max(0.0);
    result.alpha = raw_alpha;
    if result.alpha > 1.0 {
        let log_excess = (result.alpha - 1.0) / response_scale;
        if scaled_discs {
            let disc_scale = MAX_SCALED_DISC_STAR_SIZE.min((0.3 * LN_MAG * log_excess).exp2());
            result.disc_size *= disc_scale.max(1.0);
            result.glare_alpha = (disc_scale / 4.0).min(0.5);
            result.glare_size = result.disc_size * 3.0;
        } else {
            let disc_scale = (LN_MAG * log_excess + 2.0).min(100.0);
            result.glare_alpha = ((disc_scale - 2.0) / 4.0).min(GLARE_OPACITY);
            result.glare_size = 2.0 * disc_scale * size;
        }
        result.alpha = 1.0;
    }
    result
}

/// Overflow-safe dim soft-clip `sqrt(brightness^2 - threshold^2)` evaluated in `f64`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "matches Celestia psfSoftClip f64 intermediate -> f32 output without overflow"
)]
pub fn psf_soft_clip(brightness: f32, threshold: f32) -> f32 {
    if brightness <= threshold {
        return 0.0;
    }
    let value = f64::from(brightness);
    let gate = f64::from(threshold);
    ((value - gate) * (value + gate)).sqrt() as f32
}

/// Map Vega-normalized irradiance to cone peak radiance over 96-DPI logical pixels.
///
/// The integral of `max(1 - r / point_radius, 0)` over the 2D disc is `pi * r^2 / 3`.
#[must_use]
pub fn psf_peak_radiance_scale(
    point_radius: f32,
    exposure: f32,
    atmosphere_brightness: f32,
) -> f32 {
    exposure * atmosphere_brightness * 3.0 / (PI * point_radius * point_radius)
}

/// Source-space minimum irradiance threshold below which stars soft-clip to zero.
#[must_use]
pub fn psf_minimum_irradiance(peak_radiance_scale: f32, dim_gate: f32) -> f32 {
    if peak_radiance_scale > 0.0 {
        dim_gate / peak_radiance_scale
    } else {
        f32::INFINITY
    }
}

/// Atmospheric attenuation factor derived from faintest visible magnitudes with/without air.
#[must_use]
pub fn psf_atmosphere_brightness(
    faintest_magnitude: f32,
    faintest_magnitude_without_atmosphere: f32,
) -> f32 {
    mag_to_irradiance(faintest_magnitude_without_atmosphere - faintest_magnitude).min(1.0)
}

/// Smoothly fade eye-PSF glow in over peak radiance `[1.0, 2.0]`.
#[must_use]
pub fn psf_glow_onset(peak_radiance: f32) -> f32 {
    smooth_step(peak_radiance - 1.0)
}

/// Smoothly fade reflective-body glare over `[1, 2]` times the limb-overflow threshold.
#[must_use]
pub fn psf_reflective_glow_onset(glow_peak: f32, linked_glow_peak: f32) -> f32 {
    if linked_glow_peak > 0.0 {
        psf_glow_onset(glow_peak / linked_glow_peak)
    } else {
        1.0
    }
}

/// Fade the point-star cone out smoothly as a resolved stellar disc grows past `1` pixel.
#[must_use]
pub fn psf_point_fade(disc_radius_pixels: f32, point_radius: f32, point_scale: f32) -> f32 {
    let fade_end = (point_radius * point_scale).max(2.0);
    smooth_step((fade_end - disc_radius_pixels) / (fade_end - 1.0))
}

/// Normalize linear RGB using green as a V-band proxy, returning `(tint, green_scale)`.
///
/// Mirrors `celestia::render::psfGreenNormalization`: desaturates toward
/// `saturation_limit` and returns a max-channel-normalized tint together with
/// `green_scale = 1.0 / g` to fold into peak radiance.
#[must_use]
pub fn psf_green_normalization(rgb: Vec3, saturation_limit: f32) -> (Vec3, f32) {
    let mx = rgb.x.max(rgb.y).max(rgb.z);
    if mx <= 0.0 {
        return (rgb, 1.0);
    }

    let mut r = rgb.x / mx;
    let mut g = rgb.y / mx;
    let mut b = rgb.z / mx;

    let mn = r.min(g).min(b);
    let delta = saturation_limit - mn;
    if delta > 0.0 {
        let dr = 1.0 - r;
        let dg = 1.0 - g;
        let db = 1.0 - b;
        r = (r + delta * dr * dr).min(1.0);
        g = (g + delta * dg * dg).min(1.0);
        b = (b + delta * db * db).min(1.0);
    }

    let green_scale = if g > 0.0 { 1.0 / g } else { 1.0 };
    (Vec3::new(r, g, b), green_scale)
}

/// Compute the visibility-tightened Spencer PSF cutoff radius in unscaled pixels.
///
/// Matches `shaders/psfstarglow_vert.glsl`.
#[must_use]
pub fn psf_glow_effective_radius(
    peak_radiance: f32,
    alpha: f32,
    psf_a: f32,
    psf_b: f32,
    min_vis_rad: f32,
) -> f32 {
    if peak_radiance <= 0.0 || psf_a <= 0.0 || psf_b <= 0.0 {
        return 0.0;
    }
    let p04 = peak_radiance.powf(0.4);
    let r_full = p04 / psf_a;
    let t_val = min_vis_rad / alpha.max(1.0e-3);
    let r_eff = p04 / (psf_a + t_val.powf(0.4) / psf_b);
    r_eff.min(r_full)
}

/// Evaluate the PSF point (cone) linear RGB radiance at physical pixel offset `pixel_dist`.
///
/// Matches `shaders/psfstarpoint_frag.glsl` and `shaders/psf_star.wgsl`.
#[must_use]
pub fn psf_point_eval(
    pixel_dist: f32,
    point_radius: f32,
    point_scale: f32,
    peak_radiance: f32,
    color: Vec3,
) -> Vec3 {
    let px = pixel_dist / point_scale.max(1.0e-5);
    let falloff = (1.0 - px / point_radius.max(1.0e-5)).clamp(0.0, 1.0);
    color * (falloff * peak_radiance)
}

/// Evaluate the Spencer (1995) photopic eye-PSF linear RGB radiance at unscaled pixel
/// distance `unscaled_px`.
///
/// Matches `shaders/psfstarglow_frag.glsl` and `shaders/psf_glow.wgsl`.
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "matches the exact uniform + varying inputs of psfstarglow_frag.glsl"
)]
pub fn psf_glow_eval(
    unscaled_px: f32,
    peak_radiance: f32,
    alpha: f32,
    limb_radius: f32,
    psf_a: f32,
    psf_b: f32,
    min_vis_rad: f32,
    color: Vec3,
) -> Vec3 {
    let r_eff = psf_glow_effective_radius(peak_radiance, alpha, psf_a, psf_b, min_vis_rad);
    if unscaled_px >= r_eff || r_eff <= 0.0 {
        return Vec3::ZERO;
    }
    let p04 = peak_radiance.powf(0.4);
    let safe_px = unscaled_px.max(1.0e-4);
    let base = p04 / safe_px - psf_a;
    if base <= 0.0 {
        return Vec3::ZERO;
    }
    let s = base * psf_b;
    let val = (s * s * s.sqrt()).min(peak_radiance);

    let mut brightness = val * alpha;
    if limb_radius > 0.0 && unscaled_px < limb_radius && peak_radiance > 1.0 {
        let base_l = (p04 / limb_radius - psf_a).max(0.0);
        let s_l = base_l * psf_b;
        let val_limb = (s_l * s_l * s_l.sqrt()).min(peak_radiance);
        let fade_exp = if val_limb > 0.0 {
            1.0 + (peak_radiance / val_limb).log2()
        } else {
            10.0
        };
        let alpha_fade = alpha.powf(fade_exp);
        let t = (1.0 - unscaled_px / limb_radius)
            .clamp(0.0, 1.0)
            .sqrt()
            .sqrt()
            .sqrt();
        let val_plateau = val_limb + (peak_radiance - val_limb) * t;
        brightness = (val_plateau * alpha_fade).max(val_limb * alpha);
    }

    color * brightness
}

/// Approximate linear-light stellar RGB color for a [`SpectralClass`].
#[must_use]
pub const fn spectral_class_linear_color(class: SpectralClass) -> Vec3 {
    match class {
        SpectralClass::O | SpectralClass::Wc | SpectralClass::Wn | SpectralClass::Wo => {
            Vec3::new(0.61, 0.70, 1.0)
        }
        SpectralClass::B => Vec3::new(0.67, 0.76, 1.0),
        SpectralClass::A => Vec3::new(0.84, 0.89, 1.0),
        SpectralClass::F => Vec3::new(0.98, 0.97, 0.95),
        SpectralClass::G => Vec3::new(1.0, 0.95, 0.86),
        SpectralClass::K => Vec3::new(1.0, 0.80, 0.56),
        SpectralClass::M
        | SpectralClass::C
        | SpectralClass::R
        | SpectralClass::N
        | SpectralClass::S => Vec3::new(1.0, 0.62, 0.36),
        SpectralClass::L | SpectralClass::T | SpectralClass::Y => Vec3::new(0.92, 0.38, 0.22),
        SpectralClass::Da
        | SpectralClass::Db
        | SpectralClass::Dc
        | SpectralClass::Do
        | SpectralClass::Dq
        | SpectralClass::Dz
        | SpectralClass::D
        | SpectralClass::Dx => Vec3::new(0.80, 0.88, 1.0),
        SpectralClass::Unknown => Vec3::new(1.0, 1.0, 1.0),
    }
}

/// Packed GPU instance record for `psf_star.wgsl` and `psf_glow.wgsl` (`36` bytes = `9 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PsfStarInstance {
    /// Camera-relative star position (light-years or scene units).
    pub position: Vec3,
    /// Peak linear radiance (folded with `green_scale` and soft-clipping).
    pub peak_radiance: f32,
    /// Green-normalized linear RGB tint.
    pub color: Vec3,
    /// Glow fade alpha in `[0.0, 1.0]` (`1.0` for point cones).
    pub alpha: f32,
    /// Resolved-body limb radius in unscaled pixels (`0.0` for point sources).
    pub limb_radius: f32,
}

impl PsfStarInstance {
    /// Byte stride of one packed [`PsfStarInstance`] in a GPU vertex/instance buffer.
    pub const BYTE_STRIDE: usize = 36;

    /// Serialize this instance into 36 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.peak_radiance,
            self.color.x,
            self.color.y,
            self.color.z,
            self.alpha,
            self.limb_radius,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Batched PSF point, glow, and oversize-billboard star instances for one frame.
#[derive(Clone, Debug, Default)]
pub struct PsfStarBatch {
    /// Point-cone star instances rendered with `psf_star.wgsl`.
    pub point_stars: Vec<PsfStarInstance>,
    /// Eye-PSF glow star instances rendered with `psf_glow.wgsl`.
    pub glow_stars: Vec<PsfStarInstance>,
    /// Oversize glow instances whose support exceeds hardware point-sprite caps.
    pub large_glow_stars: Vec<PsfStarInstance>,
}

impl PsfStarBatch {
    /// Clear all instance buffers while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.point_stars.clear();
        self.glow_stars.clear();
        self.large_glow_stars.clear();
    }

    /// Append one star with camera-relative `position`, linear RGB `star_color`,
    /// apparent `irradiance`, and optional resolved `disc_radius_pixels`.
    pub fn push_star(
        &mut self,
        position: Vec3,
        star_color: Vec3,
        irradiance: f32,
        disc_radius_pixels: f32,
        params: &PsfFrameParams,
    ) {
        if !irradiance.is_finite() || irradiance <= params.minimum_irradiance {
            return;
        }
        let raw_peak = irradiance * params.peak_rad_scale;
        let peak_rad = psf_soft_clip(raw_peak, params.dim_gate);
        if peak_rad <= 0.0 {
            return;
        }

        let (linear_tint, green_scale) = psf_green_normalization(star_color, PSF_SATURATION_LIMIT);
        let peak_rad_col = peak_rad * green_scale;
        let point_fade = if disc_radius_pixels > 0.0 {
            psf_point_fade(disc_radius_pixels, params.point_radius, params.point_scale)
        } else {
            1.0
        };

        if point_fade > 0.0 {
            self.point_stars.push(PsfStarInstance {
                position,
                peak_radiance: peak_rad_col * point_fade,
                color: linear_tint,
                alpha: 1.0,
                limb_radius: 0.0,
            });
        }

        if peak_rad_col > 1.0 && params.psf_a > 0.0 {
            let alpha = psf_glow_onset(peak_rad_col);
            let glow_peak = if params.max_irradiance > 0.0 {
                (1.0 - 1.0 / (peak_rad_col / params.max_irradiance + 1.0)) * params.max_irradiance
            } else {
                peak_rad_col
            };
            let limb_unscaled = if disc_radius_pixels > 0.0 {
                disc_radius_pixels / params.point_scale
            } else {
                0.0
            };
            let instance = PsfStarInstance {
                position,
                peak_radiance: glow_peak,
                color: linear_tint,
                alpha,
                limb_radius: limb_unscaled,
            };
            if glow_peak > params.glow_peak_large_threshold {
                self.large_glow_stars.push(instance);
            } else {
                self.glow_stars.push(instance);
            }
        }
    }

    /// Populate batches directly from an octree visibility query (`alestia-engine::StarOctree`).
    pub fn build_from_visible_stars(
        &mut self,
        observer_ly: Vec3,
        visible: &[VisibleStar<'_>],
        params: &PsfFrameParams,
    ) {
        self.clear();
        for hit in visible {
            if hit.distance_ly > STAR_DISTANCE_LIMIT {
                continue;
            }
            let rel_pos = hit.star.position() - observer_ly;
            let color = spectral_class_linear_color(hit.star.spectral_class().spectral_class());
            self.push_star(rel_pos, color, hit.irradiance, 0.0, params);
        }
    }

    /// Pack a slice of [`PsfStarInstance`]s into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_instances(instances: &[PsfStarInstance]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(instances.len() * PsfStarInstance::BYTE_STRIDE);
        for inst in instances {
            bytes.extend_from_slice(&inst.to_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps * b.abs().max(1.0)
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF soft clipping preserves its curve without overflowing finite peaks"
    #[test]
    fn psf_soft_clipping_preserves_curve_without_overflowing_finite_peaks() {
        assert_eq!(psf_soft_clip(2.0, 3.0), 0.0);
        assert_eq!(psf_soft_clip(1.0, f32::INFINITY), 0.0);
        assert!(approx(psf_soft_clip(5.0, 3.0), 4.0, 1.0e-6));

        for peak in [1.0e20_f32, 1.0e30, f32::MAX] {
            let actual = psf_soft_clip(peak, peak * 0.5);
            let p = f64::from(peak);
            let g = p * 0.5;
            assert!(actual.is_finite());
            #[expect(
                clippy::cast_possible_truncation,
                reason = "reference f64 soft-clip check downcasts to f32 for tolerance comparison"
            )]
            let expected = (p * p - g * g).sqrt() as f32;
            assert!(approx(actual, expected, 1.0e-5));
        }

        let gate = 1.0e20_f32;
        let peak = gate.next_up();
        let p = f64::from(peak);
        let g = f64::from(gate);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "reference f64 soft-clip check downcasts to f32 for tolerance comparison"
        )]
        let expected = ((p - g) * (p + g)).sqrt() as f32;
        assert!(approx(psf_soft_clip(peak, gate), expected, 1.0e-5));
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF glow fades in between peak radiance one and two"
    #[test]
    fn psf_glow_fades_in_between_peak_radiance_one_and_two() {
        assert_eq!(psf_glow_onset(0.0), 0.0);
        assert_eq!(psf_glow_onset(0.5), 0.0);
        assert_eq!(psf_glow_onset(1.0), 0.0);
        assert!(approx(psf_glow_onset(1.25), 0.156_25, 1.0e-6));
        assert!(approx(psf_glow_onset(1.5), 0.5, 1.0e-6));
        assert!(approx(psf_glow_onset(1.75), 0.843_75, 1.0e-6));
        assert_eq!(psf_glow_onset(2.0), 1.0);
        assert_eq!(psf_glow_onset(100.0), 1.0);
        assert_eq!(psf_glow_onset(f32::MAX), 1.0);
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF glow onset is continuous at both thresholds"
    #[test]
    fn psf_glow_onset_is_continuous_at_both_thresholds() {
        let above_one = psf_glow_onset(1.0_f32.next_up());
        assert!(above_one > 0.0);
        assert!(above_one < 1.0e-6);
        assert_eq!(psf_glow_onset(1.0_f32.next_down()), 0.0);

        assert!(psf_glow_onset(2.0_f32.next_down()) > 1.0 - 1.0e-6);
        assert_eq!(psf_glow_onset(2.0_f32.next_up()), 1.0);
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF glow onset is bounded and monotonic"
    #[test]
    fn psf_glow_onset_is_bounded_and_monotonic() {
        let mut previous = 0.0_f32;
        for i in 0..=300_u16 {
            let alpha = psf_glow_onset(f32::from(i) / 100.0);
            assert!(alpha >= previous);
            assert!((0.0..=1.0).contains(&alpha));
            previous = alpha;
        }
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF point fades out as the disc resolves"
    #[test]
    fn psf_point_fades_out_as_disc_resolves() {
        assert_eq!(psf_point_fade(0.0, 1.5, 1.0), 1.0);
        assert_eq!(psf_point_fade(0.5, 1.5, 1.0), 1.0);
        assert_eq!(psf_point_fade(1.0, 1.5, 1.0), 1.0);
        assert!(approx(psf_point_fade(1.25, 1.5, 1.0), 0.843_75, 1.0e-6));
        assert!(approx(psf_point_fade(1.5, 1.5, 1.0), 0.5, 1.0e-6));
        assert!(approx(psf_point_fade(1.75, 1.5, 1.0), 0.156_25, 1.0e-6));
        assert_eq!(psf_point_fade(2.0, 1.5, 1.0), 0.0);
        assert_eq!(psf_point_fade(100.0, 1.5, 1.0), 0.0);
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF reflective glow fades smoothly at the limb overflow threshold"
    #[test]
    fn psf_reflective_glow_fades_smoothly_at_limb_overflow_threshold() {
        assert_eq!(psf_reflective_glow_onset(10.0, 0.0), 1.0);
        for linked_peak in [0.1_f32, 1.0, 10.0, 1000.0] {
            assert_eq!(psf_reflective_glow_onset(0.0, linked_peak), 0.0);
            assert_eq!(psf_reflective_glow_onset(linked_peak, linked_peak), 0.0);
            assert!(approx(
                psf_reflective_glow_onset(1.5 * linked_peak, linked_peak),
                0.5,
                1.0e-6
            ));
            assert_eq!(
                psf_reflective_glow_onset(2.0 * linked_peak, linked_peak),
                1.0
            );
            assert_eq!(
                psf_reflective_glow_onset(10.0 * linked_peak, linked_peak),
                1.0
            );
            assert_eq!(
                psf_reflective_glow_onset(linked_peak.next_down(), linked_peak),
                0.0
            );
            assert!(psf_reflective_glow_onset(linked_peak.next_up(), linked_peak) < 1.0e-6);
            assert!(
                psf_reflective_glow_onset((2.0 * linked_peak).next_down(), linked_peak)
                    > 1.0 - 1.0e-6
            );

            let mut previous = 0.0_f32;
            for i in 0..=300_u16 {
                let alpha =
                    psf_reflective_glow_onset(linked_peak * (f32::from(i) / 100.0), linked_peak);
                assert!(alpha >= previous);
                assert!((0.0..=1.0).contains(&alpha));
                previous = alpha;
            }
        }
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF point transition follows the DPI-scaled cone radius"
    #[test]
    fn psf_point_transition_follows_dpi_scaled_cone_radius() {
        assert!(approx(psf_point_fade(1.5, 1.0, 1.0), 0.5, 1.0e-6));
        assert!(approx(psf_point_fade(1.5, 1.0, 0.5), 0.5, 1.0e-6));
        assert!(approx(psf_point_fade(2.0, 1.5, 2.0), 0.5, 1.0e-6));
        assert!(approx(psf_point_fade(2.0, 3.0, 1.0), 0.5, 1.0e-6));
        assert_eq!(psf_point_fade(3.0, 1.5, 2.0), 0.0);
        assert!(approx(psf_point_fade(10.5, 10.0, 2.0), 0.5, 1.0e-6));
        assert_eq!(psf_point_fade(20.0, 10.0, 2.0), 0.0);
    }

    /// Direct port of `psf_test.cpp`:
    /// "PSF point fade is continuous and monotonic across radii and DPI scales"
    #[test]
    fn psf_point_fade_is_continuous_and_monotonic_across_radii_and_dpi_scales() {
        for radius in [1.0_f32, 1.5, 10.0] {
            for scale in [0.5_f32, 1.0, 2.0, 4.0] {
                let fade_end = (radius * scale).max(2.0);
                assert_eq!(psf_point_fade(1.0, radius, scale), 1.0);
                assert!(psf_point_fade(1.0_f32.next_up(), radius, scale) > 1.0 - 1.0e-6);
                assert!(psf_point_fade(fade_end.next_down(), radius, scale) < 1.0e-6);
                assert_eq!(psf_point_fade(fade_end, radius, scale), 0.0);

                let mut previous = 1.0_f32;
                for i in 0..=200_u16 {
                    let disc_radius = f32::from(i) * fade_end / 100.0;
                    let fade = psf_point_fade(disc_radius, radius, scale);
                    assert!(fade <= previous);
                    assert!((0.0..=1.0).contains(&fade));
                    previous = fade;
                }
            }
        }
    }

    /// Direct port of `psf_test.cpp`:
    /// "Flux response preserves legacy point size opacity and glare"
    #[test]
    fn flux_response_preserves_legacy_point_size_opacity_and_glare() {
        for scaled in [false, true] {
            let scale = 0.1667_f32 * if scaled { 2.0 } else { 1.0 };
            let faintest = 8.0_f32;
            let saturation = faintest - 1.0 / scale;
            for magnitude in [-50.0_f32, -3.0, 0.0, 2.0, 6.0, 8.0, 20.0] {
                let mut alpha = ((faintest - magnitude) * scale).max(0.0);
                let mut size = 5.0_f32;
                let mut glare_size = 0.0_f32;
                let mut glare_alpha = 0.0_f32;
                if alpha > 1.0 {
                    if scaled {
                        let disc_scale =
                            MAX_SCALED_DISC_STAR_SIZE.min((0.3 * (saturation - magnitude)).exp2());
                        size *= disc_scale.max(1.0);
                        glare_size = size * 3.0;
                        glare_alpha = (disc_scale / 4.0).min(0.5);
                    } else {
                        let disc_scale = (saturation - magnitude + 2.0).min(100.0);
                        glare_size = 10.0 * disc_scale;
                        glare_alpha = ((disc_scale - 2.0) / 4.0).min(GLARE_OPACITY);
                    }
                    alpha = 1.0;
                }
                let actual = legacy_point_appearance(
                    mag_to_irradiance(magnitude),
                    5.0,
                    scaled,
                    faintest / LN_MAG,
                    scale * LN_MAG,
                    0.0,
                );
                assert!(approx(actual.disc_size, size, 1.0e-4));
                assert!(approx(actual.alpha, alpha, 1.0e-4));
                assert!(approx(actual.glare_size, glare_size, 1.0e-4));
                assert!(approx(actual.glare_alpha, glare_alpha, 1.0e-4));
            }
        }
    }

    /// Direct port of `psf_test.cpp`:
    /// "Legacy flux response handles dark and overflowing sources"
    #[test]
    fn legacy_flux_response_handles_dark_and_overflowing_sources() {
        for scaled in [false, true] {
            let dark = legacy_point_appearance(0.0, 5.0, scaled, 8.0, 0.2, 0.0);
            assert_eq!(dark.alpha, 0.0);
            assert_eq!(dark.glare_size, 0.0);
            assert_eq!(dark.glare_alpha, 0.0);

            let bright = legacy_point_appearance(f32::INFINITY, 5.0, scaled, 8.0, 0.2, 0.0);
            assert_eq!(bright.alpha, 1.0);
            assert!(bright.disc_size.is_finite());
            assert!(bright.glare_size.is_finite());
            assert!(bright.glare_alpha > 0.0);
        }
    }

    #[test]
    fn green_normalization_and_psf_batching_preserve_dynamic_range() {
        let (tint, g_scale) = psf_green_normalization(Vec3::new(1.0, 0.5, 0.0), 0.1);
        assert!(tint.z >= 0.09);
        assert!(g_scale > 1.0);
        assert!(approx(tint.y * g_scale, 1.0, 1.0e-5));

        let cfg = PsfConfig::default();
        let atmo = psf_atmosphere_brightness(6.0, 6.0);
        assert_eq!(atmo, 1.0);
        let params = PsfFrameParams::from_config(&cfg, atmo);
        let mut batch = PsfStarBatch::default();

        // Bright Vega-like star produces both point cone and eye-PSF glow.
        batch.push_star(Vec3::new(0.0, 0.0, -10.0), Vec3::ONE, 1.0, 0.0, &params);
        // Very dim star below dim gate is culled cleanly.
        batch.push_star(Vec3::new(1.0, 0.0, -10.0), Vec3::ONE, 1.0e-9, 0.0, &params);
        assert_eq!(batch.point_stars.len(), 1);
        assert_eq!(batch.glow_stars.len() + batch.large_glow_stars.len(), 1);

        let glow = psf_glow_eval(
            2.0,
            50.0,
            1.0,
            0.0,
            params.psf_a,
            params.psf_b,
            params.min_vis_rad,
            Vec3::ONE,
        );
        assert!(glow.x > 0.0 && glow.x.is_finite());
    }
}
