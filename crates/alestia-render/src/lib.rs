#![deny(unsafe_code)]
//! `wgpu`/WGSL linear-HDR astronomical renderer for Alestia (`FR-032`, `FR-033`, `NFR-005`).
//!
//! Provides linear-light HDR color management and sRGB tone mapping, stateful CMOD
//! material/pipeline binding ([`RenderContext`]), irradiance-based Greg Spencer (1995)
//! Point Spread Function (PSF) star batching, portable WGSL shaders validated via `naga`,
//! depth-partitioned multi-interval render queue orchestration, and a headless/windowed
//! `wgpu` renderer backed by `Rgba16Float` HDR targets.
//!
//! ```
//! use alestia_render::{HdrOutputConfig, ToneMappingMode, tone_map_linear};
//! use glam::Vec3;
//!
//! let mapped = tone_map_linear(Vec3::splat(1.0), ToneMappingMode::Manual, 1.0);
//! assert!((mapped.x - (1.0 - (-1.0_f32).exp())).abs() < 1.0e-6);
//! assert!(HdrOutputConfig::default().srgb_rendering);
//! ```

pub mod atmosphere;
pub mod color_space;
pub mod context;
pub mod dso_render;
pub mod gpu;
pub mod guides;
pub mod mesh_and_effects;
pub mod overlay;
pub mod planet;
pub mod projection;
pub mod psf;
pub mod queue;
pub mod rings;
pub mod shaders;
pub mod snapshot;
pub mod virtual_tex_stream;

pub use atmosphere::{
    AtmosphereParams, AtmosphereSample, integrate_atmosphere_limb, mie_phase, ray_sphere_intersect,
    rayleigh_phase,
};
pub use color_space::{
    HALF_FLOAT_MAX, HdrOutputConfig, MaterialColorSpace, ToneMappingMode, convert_overlay_color,
    linear_to_srgb, linear_to_srgb_channel, post_process_pixel, srgb_to_linear,
    srgb_to_linear_channel, tone_map_linear,
};
pub use context::{PipelineState, RenderContext, RenderPass, ResolvedMaterial};
pub use dso_render::{
    DsoRenderItem, GLOBULAR_CLIP_DISTANCE_LY, GalaxyBlobInstance, GalaxyTemplate,
    GlobularClusterModel, GlobularStarInstance, prepare_dso_render_item,
};
pub use gpu::{
    DEPTH_FORMAT, DeepSkyAndOverlayPipelines, FrameUniforms, GpuContext, GpuError,
    HDR_COLOR_FORMAT, OFFSCREEN_OUTPUT_FORMAT, OffscreenHdrTarget, PostProcessUniforms,
    RenderTargetDesc, SoftwareStarfieldRenderer, SolarSystemPipelines, StarfieldRenderer,
    aligned_bytes_per_row,
};
pub use guides::{
    GuideLineBatch, GuideVertex, MarkerSymbol, ReferenceMarkKind, RenderFlags, SkyGridKind,
};
pub use mesh_and_effects::{
    CmodGpuSubmesh, CmodGpuVertex, CometTailGeometry, CometTailVertex, TidalDistortionMesh,
    TidalVertex, prepare_cmod_model,
};
pub use overlay::{OverlayPassKind, OverlayQuadVertex, OverlayQueue, composite_over_linear};
pub use planet::{
    EclipseShadow, LightSource, LodSphereMesh, MAX_ECLIPSE_SHADOWS, PlanetMaterial, PlanetVertex,
    eclipse_shadow_factor, shade_planet_surface,
};
pub use projection::{
    ProjectionMode, WarpMesh, WarpMeshError, WarpMeshNode, WarpMeshVertex, project_fisheye,
    unproject_fisheye,
};
pub use psf::{
    BASE_STAR_DISC_SIZE, GLARE_OPACITY, LegacyPointAppearance, MAX_SCALED_DISC_STAR_SIZE,
    PSF_SATURATION_LIMIT, PsfConfig, PsfFrameParams, PsfStarBatch, PsfStarInstance,
    STAR_DISTANCE_LIMIT, StarStyle, legacy_point_appearance, psf_atmosphere_brightness,
    psf_glow_effective_radius, psf_glow_eval, psf_glow_onset, psf_green_normalization,
    psf_minimum_irradiance, psf_peak_radiance_scale, psf_point_eval, psf_point_fade,
    psf_reflective_glow_onset, psf_soft_clip, spectral_class_linear_color,
};
pub use queue::{CameraProjection, FrameRenderPlan, IntervalPass, perspective_wgpu};
pub use rings::{
    RingGeometry, RingVertex, planet_shadow_on_ring, ring_shadow_on_planet,
    ring_system_render_entries, shade_ring_fragment,
};
pub use shaders::{
    ALL_SHADERS, ATMOSPHERE_WGSL, CMOD_WGSL, COMET_WGSL, GALAXY_WGSL, GLOBULAR_WGSL,
    GUIDE_LINE_WGSL, LARGE_STAR_WGSL, OVERLAY_UI_WGSL, PLANET_WGSL, POST_SRGB_WGSL,
    POST_WARPMESH_WGSL, PSF_GLOW_WGSL, PSF_STAR_WGSL, RING_WGSL, STAR_WGSL, ShaderValidationError,
    TEXT_WGSL, TIDAL_WGSL, validate_wgsl,
};
pub use snapshot::{
    GOLDEN_MAX_RMSE, GOLDEN_MIN_SSIM, GoldenScene, compute_rmse, compute_ssim, frame_fnv1a_64,
    render_golden_scene,
};
pub use virtual_tex_stream::{
    ResolvedTile, StreamerStats, TileDecodeFn, TileUvRect, VirtualTextureStreamer,
};

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[
    alestia_astro::CRATE_VERSION,
    alestia_engine::CRATE_VERSION,
    alestia_font::CRATE_VERSION,
    alestia_image::CRATE_VERSION,
    alestia_math::CRATE_VERSION,
    alestia_model::CRATE_VERSION,
];
