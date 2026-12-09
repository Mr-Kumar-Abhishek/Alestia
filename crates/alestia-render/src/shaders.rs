//! Embedded portable WGSL shader modules and static `naga` validation (`FR-032`, `FR-033`).

use std::error::Error;
use std::fmt;

/// Linear HDR -> tone-mapping -> IEC 61966-2-1 sRGB post-process WGSL module.
pub const POST_SRGB_WGSL: &str = include_str!("../shaders/post_srgb.wgsl");
/// Irradiance PSF point (cone) WGSL module.
pub const PSF_STAR_WGSL: &str = include_str!("../shaders/psf_star.wgsl");
/// Irradiance Spencer (1995) eye-PSF glow WGSL module.
pub const PSF_GLOW_WGSL: &str = include_str!("../shaders/psf_glow.wgsl");
/// Legacy point/fuzzy star billboard WGSL module.
pub const STAR_WGSL: &str = include_str!("../shaders/star.wgsl");
/// Legacy large-star / glare billboard WGSL module.
pub const LARGE_STAR_WGSL: &str = include_str!("../shaders/largestar.wgsl");
/// Planetary surface WGSL module (diffuse, normal, specular, night-lights, clouds, eclipses).
pub const PLANET_WGSL: &str = include_str!("../shaders/planet.wgsl");
/// Planetary ring WGSL module (optical-depth alpha + planet-on-ring shadow).
pub const RING_WGSL: &str = include_str!("../shaders/ring.wgsl");
/// Rayleigh/Mie atmospheric limb scattering WGSL module.
pub const ATMOSPHERE_WGSL: &str = include_str!("../shaders/atmosphere.wgsl");
/// CMOD/3DS spacecraft & asteroid mesh WGSL module (`#2784` sRGB-correct).
pub const CMOD_WGSL: &str = include_str!("../shaders/cmod.wgsl");
/// Procedural comet ion & dust tail WGSL module.
pub const COMET_WGSL: &str = include_str!("../shaders/comet.wgsl");
/// Tidal distortion / Roche-lobe plume WGSL module.
pub const TIDAL_WGSL: &str = include_str!("../shaders/tidal.wgsl");
/// Instanced galaxy sprite-blob WGSL module (`FR-037`).
pub const GALAXY_WGSL: &str = include_str!("../shaders/galaxy.wgsl");
/// Instanced King-profile globular cluster WGSL module (`FR-037`).
pub const GLOBULAR_WGSL: &str = include_str!("../shaders/globular.wgsl");
/// 3D astronomical guide-line WGSL module (`FR-037`).
pub const GUIDE_LINE_WGSL: &str = include_str!("../shaders/guide_line.wgsl");
/// Paul Bourke `.map` planetarium dome `WarpMesh` post-process WGSL module (`FR-038`).
pub const POST_WARPMESH_WGSL: &str = include_str!("../shaders/post_warpmesh.wgsl");
/// 2D R8 glyph-atlas text WGSL module (`FR-032`, `FR-037`).
pub const TEXT_WGSL: &str = include_str!("../shaders/text.wgsl");
/// 2D crosshair, selection pointer, and image overlay WGSL module (`FR-032`, `FR-037`).
pub const OVERLAY_UI_WGSL: &str = include_str!("../shaders/overlay_ui.wgsl");

/// All embedded WGSL shader sources paired with diagnostic labels.
pub const ALL_SHADERS: &[(&str, &str)] = &[
    ("post_srgb.wgsl", POST_SRGB_WGSL),
    ("psf_star.wgsl", PSF_STAR_WGSL),
    ("psf_glow.wgsl", PSF_GLOW_WGSL),
    ("star.wgsl", STAR_WGSL),
    ("largestar.wgsl", LARGE_STAR_WGSL),
    ("planet.wgsl", PLANET_WGSL),
    ("ring.wgsl", RING_WGSL),
    ("atmosphere.wgsl", ATMOSPHERE_WGSL),
    ("cmod.wgsl", CMOD_WGSL),
    ("comet.wgsl", COMET_WGSL),
    ("tidal.wgsl", TIDAL_WGSL),
    ("galaxy.wgsl", GALAXY_WGSL),
    ("globular.wgsl", GLOBULAR_WGSL),
    ("guide_line.wgsl", GUIDE_LINE_WGSL),
    ("post_warpmesh.wgsl", POST_WARPMESH_WGSL),
    ("text.wgsl", TEXT_WGSL),
    ("overlay_ui.wgsl", OVERLAY_UI_WGSL),
];

/// Errors reported while parsing or validating a WGSL module with `naga`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderValidationError {
    /// WGSL syntax or semantic parse error.
    Parse(String),
    /// `naga` IR validation failure.
    Validation(String),
}

impl fmt::Display for ShaderValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(msg) => write!(f, "WGSL parse error: {msg}"),
            Self::Validation(msg) => write!(f, "WGSL validation error: {msg}"),
        }
    }
}

impl Error for ShaderValidationError {}

/// Parse and validate a WGSL shader source module using `naga` without requiring a GPU.
///
/// # Errors
/// Returns [`ShaderValidationError`] if parsing or `naga` validation fails.
pub fn validate_wgsl(source: &str) -> Result<naga::valid::ModuleInfo, ShaderValidationError> {
    let module = naga::front::wgsl::parse_str(source)
        .map_err(|err| ShaderValidationError::Parse(err.emit_to_string(source)))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    validator
        .validate(&module)
        .map_err(|err| ShaderValidationError::Validation(err.emit_to_string(source)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_wgsl_shaders_parse_and_validate_portably() -> Result<(), ShaderValidationError>
    {
        for &(name, source) in ALL_SHADERS {
            let module = naga::front::wgsl::parse_str(source)
                .map_err(|err| ShaderValidationError::Parse(format!("{name}: {err}")))?;
            assert_eq!(
                module.entry_points.len(),
                2,
                "{name} must define vs_main and fs_main entry points"
            );
            assert_eq!(module.entry_points[0].name, "vs_main");
            assert_eq!(module.entry_points[1].name, "fs_main");
            let info = validate_wgsl(source)
                .map_err(|err| ShaderValidationError::Validation(format!("{name}: {err}")))?;
            let _ = info.get_entry_point(0);
            let _ = info.get_entry_point(1);
        }
        Ok(())
    }

    #[test]
    fn validate_wgsl_rejects_malformed_shader() {
        let bad = validate_wgsl("@vertex fn broken() -> vec4<f32> { return 42; }");
        assert!(bad.is_err());
    }
}
