//! Linear-light HDR, IEC 61966-2-1 sRGB transfer, and tone-mapping math (`FR-032`).
//!
//! Matches Celestia v1.7.0 `shaders/srgb_frag.glsl` and upstream fixes `#2784`,
//! `#2787`, and `#2794` so GPU shaders and CPU reference evaluation agree exactly.

use glam::{Vec3, Vec4};

/// Half-float (`Rgba16Float`) maximum representable finite value (`65504.0`).
pub const HALF_FLOAT_MAX: f32 = 65_504.0;

/// HDR tone-mapping operator applied in linear light before sRGB encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ToneMappingMode {
    /// No tone mapping (highlights hard-clip at display range `[0, 1]`).
    #[default]
    Off = 0,
    /// Exponential tone mapping: `1.0 - exp(-exposure * linear)`.
    Manual = 1,
    /// Narkowicz ACES filmic approximation in linear RGB space.
    Aces = 2,
    /// Simple Reinhard operator: `x / (1.0 + x)`.
    Reinhard = 3,
}

impl ToneMappingMode {
    /// Convert into the `u32` uniform discriminant expected by `post_srgb.wgsl`.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }
}

/// Color space of authored material or overlay RGB values (upstream `#2784`, `#2794`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialColorSpace {
    /// Gamma-encoded sRGB values (e.g., authored `.cmod` materials or UI/overlay RGBA).
    #[default]
    Srgb,
    /// Already-linearized light values (e.g., SSC runtime material overrides).
    Linear,
}

/// Output framebuffer color-management and tone-mapping settings (`FR-032`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrOutputConfig {
    /// Whether scene rendering occurs in linear light with sRGB transfer on output.
    pub srgb_rendering: bool,
    /// Tone-mapping curve applied before sRGB encoding.
    pub tone_mapping: ToneMappingMode,
    /// Linear exposure multiplier (`1e-3..=1e6`, default `1.0`).
    pub exposure: f32,
    /// Scene MSAA sample count (`1`, `2`, `4`, or `8`).
    pub scene_aa_samples: u32,
    /// Presentation surface MSAA sample count (`1` when resolved via post-process).
    pub present_aa_samples: u32,
}

impl Default for HdrOutputConfig {
    fn default() -> Self {
        Self {
            srgb_rendering: true,
            tone_mapping: ToneMappingMode::Manual,
            exposure: 1.0,
            scene_aa_samples: 1,
            present_aa_samples: 1,
        }
    }
}

impl HdrOutputConfig {
    /// Validate and clamp exposure and sample counts to safe ranges.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let exposure = if self.exposure.is_finite() {
            self.exposure.clamp(1.0e-3, 1.0e6)
        } else {
            1.0
        };
        Self {
            srgb_rendering: self.srgb_rendering,
            tone_mapping: self.tone_mapping,
            exposure,
            scene_aa_samples: self.scene_aa_samples.max(1),
            present_aa_samples: self.present_aa_samples.max(1),
        }
    }
}

/// Decode a single sRGB channel into linear light using IEC 61966-2-1.
#[must_use]
pub fn srgb_to_linear_channel(channel: f32) -> f32 {
    if !channel.is_finite() {
        return 0.0;
    }
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Decode an sRGB triple into linear light using IEC 61966-2-1.
#[must_use]
pub fn srgb_to_linear(rgb: Vec3) -> Vec3 {
    Vec3::new(
        srgb_to_linear_channel(rgb.x),
        srgb_to_linear_channel(rgb.y),
        srgb_to_linear_channel(rgb.z),
    )
}

/// Encode a single linear-light channel into sRGB using IEC 61966-2-1.
///
/// Mirrors `shaders/srgb_frag.glsl`: non-finite values map cleanly without
/// producing `NaN`, and inputs are clamped to `[0.0, 1.0]` before branching.
#[must_use]
pub fn linear_to_srgb_channel(channel: f32) -> f32 {
    if channel.is_nan() {
        return 0.0;
    }
    let c = channel.clamp(0.0, 1.0);
    if c >= 1.0 {
        1.0
    } else if c < 0.003_130_8 {
        12.92 * c
    } else {
        (1.055 * c.powf(1.0 / 2.4) - 0.055).clamp(0.0, 1.0)
    }
}

/// Encode a linear-light RGB triple into sRGB using IEC 61966-2-1.
#[must_use]
pub fn linear_to_srgb(rgb: Vec3) -> Vec3 {
    Vec3::new(
        linear_to_srgb_channel(rgb.x),
        linear_to_srgb_channel(rgb.y),
        linear_to_srgb_channel(rgb.z),
    )
}

/// Apply exposure and tone mapping to a linear HDR RGB value, matching `srgb_frag.glsl`.
#[must_use]
pub fn tone_map_linear(rgb: Vec3, mode: ToneMappingMode, exposure: f32) -> Vec3 {
    if mode == ToneMappingMode::Off {
        return Vec3::new(
            if rgb.x.is_nan() { 0.0 } else { rgb.x },
            if rgb.y.is_nan() { 0.0 } else { rgb.y },
            if rgb.z.is_nan() { 0.0 } else { rgb.z },
        );
    }

    let sanitize = |c: f32| -> f32 {
        if c.is_nan() {
            0.0
        } else {
            let scaled = exposure * c.clamp(0.0, HALF_FLOAT_MAX);
            if scaled.is_nan() { 0.0 } else { scaled }
        }
    };

    let x = Vec3::new(sanitize(rgb.x), sanitize(rgb.y), sanitize(rgb.z));
    match mode {
        ToneMappingMode::Off => x,
        ToneMappingMode::Manual => {
            Vec3::new(1.0 - (-x.x).exp(), 1.0 - (-x.y).exp(), 1.0 - (-x.z).exp())
        }
        ToneMappingMode::Aces => {
            let aces = |v: f32| -> f32 {
                ((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)).clamp(0.0, 1.0)
            };
            Vec3::new(aces(x.x), aces(x.y), aces(x.z))
        }
        ToneMappingMode::Reinhard => {
            Vec3::new(x.x / (1.0 + x.x), x.y / (1.0 + x.y), x.z / (1.0 + x.z))
        }
    }
}

/// Convert an overlay or UI RGBA color into the active framebuffer color space (`#2794`).
///
/// Prevents double-decoding of already-linear colors and avoids applying sRGB
/// linearization in legacy non-sRGB mode. Alpha is always preserved unchanged.
#[must_use]
pub fn convert_overlay_color(
    rgba: Vec4,
    source_space: MaterialColorSpace,
    srgb_rendering: bool,
) -> Vec4 {
    if srgb_rendering && source_space == MaterialColorSpace::Srgb {
        let lin = srgb_to_linear(rgba.truncate());
        Vec4::new(lin.x, lin.y, lin.z, rgba.w)
    } else {
        rgba
    }
}

/// Evaluate the complete HDR -> tone-map -> sRGB post-process on one pixel.
///
/// Mirrors `shaders/post_srgb.wgsl` and returns an 8-bit quantized RGBA pixel.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped normalized [0.0, 1.0] * 255.0 fits exactly in u8"
)]
pub fn post_process_pixel(hdr_rgba: Vec4, config: &HdrOutputConfig) -> [u8; 4] {
    let sanitized = config.sanitized();
    let mapped = tone_map_linear(
        hdr_rgba.truncate(),
        sanitized.tone_mapping,
        sanitized.exposure,
    );
    let encoded = if sanitized.srgb_rendering {
        linear_to_srgb(mapped)
    } else {
        mapped.clamp(Vec3::ZERO, Vec3::ONE)
    };
    let alpha = if hdr_rgba.w.is_nan() {
        0.0
    } else {
        hdr_rgba.w.clamp(0.0, 1.0)
    };
    let quantize = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    [
        quantize(encoded.x),
        quantize(encoded.y),
        quantize(encoded.z),
        quantize(alpha),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_transfer_roundtrips_and_handles_non_finite_values() {
        for &c in &[0.0_f32, 0.001, 0.003_130_8, 0.04045, 0.25, 0.5, 0.8, 1.0] {
            let lin = srgb_to_linear_channel(c);
            let rt = linear_to_srgb_channel(lin);
            assert!(
                (rt - c).abs() < 1.0e-6,
                "sRGB roundtrip failed for {c}: got {rt}"
            );
        }

        // Half-float overflow (+inf) and NaN must never produce NaN in sRGB output.
        assert_eq!(linear_to_srgb_channel(f32::INFINITY), 1.0);
        assert_eq!(linear_to_srgb_channel(f32::NEG_INFINITY), 0.0);
        assert_eq!(linear_to_srgb_channel(f32::NAN), 0.0);
    }

    #[test]
    fn manual_tone_mapping_matches_exact_exponential_curve() {
        let exposure = 2.5_f32;
        let linear = Vec3::new(0.2, 1.0, 4.0);
        let mapped = tone_map_linear(linear, ToneMappingMode::Manual, exposure);
        for i in 0..3 {
            let expected = 1.0 - (-exposure * linear[i]).exp();
            assert!((mapped[i] - expected).abs() < 1.0e-6);
        }

        // Non-finite HDR pixels are clamped/sanitized safely.
        let extreme = tone_map_linear(
            Vec3::new(f32::INFINITY, f32::NAN, -3.0),
            ToneMappingMode::Manual,
            1.0,
        );
        assert!(extreme.x.is_finite() && (extreme.x - 1.0).abs() < 1.0e-6);
        assert_eq!(extreme.y, 0.0);
        assert_eq!(extreme.z, 0.0);
    }

    #[test]
    fn aces_reinhard_and_off_tone_mappers_behave_monotonically() {
        for mode in [
            ToneMappingMode::Manual,
            ToneMappingMode::Aces,
            ToneMappingMode::Reinhard,
        ] {
            let mut prev = 0.0_f32;
            for step in 0..=100_u16 {
                let l = f32::from(step) * 0.2;
                let y = tone_map_linear(Vec3::splat(l), mode, 1.0).x;
                assert!(y >= prev - 1.0e-6);
                assert!((0.0..=1.0).contains(&y));
                prev = y;
            }
        }

        let off = tone_map_linear(Vec3::new(3.5, 0.5, 0.0), ToneMappingMode::Off, 2.0);
        assert_eq!(off, Vec3::new(3.5, 0.5, 0.0));
    }

    #[test]
    fn overlay_colorspace_prevents_double_decoding_regression_2794() {
        let authored_srgb = Vec4::new(0.8, 0.6, 0.02, 0.75);
        let decoded_once = convert_overlay_color(authored_srgb, MaterialColorSpace::Srgb, true);
        assert!((decoded_once.x - 0.603_827).abs() < 1.0e-4);
        assert!((decoded_once.y - 0.318_547).abs() < 1.0e-4);
        assert!((decoded_once.z - 0.001_547_99).abs() < 1.0e-5);
        assert_eq!(decoded_once.w, 0.75);

        // Already-linear color must NOT be decoded a second time.
        let retained = convert_overlay_color(decoded_once, MaterialColorSpace::Linear, true);
        assert_eq!(retained, decoded_once);

        // Legacy non-sRGB mode leaves both unchanged.
        assert_eq!(
            convert_overlay_color(authored_srgb, MaterialColorSpace::Srgb, false),
            authored_srgb
        );
        assert_eq!(
            convert_overlay_color(decoded_once, MaterialColorSpace::Linear, false),
            decoded_once
        );
    }

    #[test]
    fn post_process_pixel_applies_exposure_and_srgb_encoding() {
        let cfg = HdrOutputConfig {
            srgb_rendering: true,
            tone_mapping: ToneMappingMode::Manual,
            exposure: 1.0,
            scene_aa_samples: 1,
            present_aa_samples: 1,
        };
        let px = post_process_pixel(Vec4::new(1.0, 0.0, 100.0, 1.0), &cfg);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "sRGB channel in [0, 1] scaled by 255 fits in u8"
        )]
        let expected_r = (linear_to_srgb_channel(1.0 - (-1.0_f32).exp()) * 255.0).round() as u8;
        assert_eq!(px[0], expected_r);
        assert_eq!(px[1], 0);
        assert_eq!(px[2], 255);
        assert_eq!(px[3], 255);
    }
}
