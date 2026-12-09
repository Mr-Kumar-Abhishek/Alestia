#![forbid(unsafe_code)]
//! Application orchestration, `celestia.cfg` loader, catalog loaders, and `EclipseFinder` for Alestia.
//!
//! # Examples
//!
//! ```
//! use alestia_core::{CelestiaConfig, ToneMappingMode, read_celestia_config_str};
//!
//! let mut cfg = CelestiaConfig::default();
//! read_celestia_config_str(
//!     r#"Configuration { SRGBRendering true ToneMappingMode "Manual" }"#,
//!     &mut cfg,
//! )?;
//! assert!(cfg.render_details.output.srgb);
//! assert_eq!(cfg.render_details.output.tone_mapping, ToneMappingMode::Manual);
//! # Ok::<(), alestia_core::ConfigError>(())
//! ```

pub mod catalog;
pub mod config;
pub mod eclipse;
pub mod loaders;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[
    alestia_astro::CRATE_VERSION,
    alestia_engine::CRATE_VERSION,
    alestia_ephem::CRATE_VERSION,
    alestia_math::CRATE_VERSION,
    alestia_script::CRATE_VERSION,
    alestia_util::CRATE_VERSION,
];

pub use catalog::{CatalogSession, CatalogStats, UniverseCatalog, load_universe_catalog};
pub use config::{
    AtmosphereRenderConfig, CelestiaConfig, ConfigError, ConfigPaths, FontConfig,
    MeasurementSystem, MouseConfig, ObserverConfig, OutputRenderConfig, ProjectionMode,
    RenderDetails, ScriptSystemAccessPolicy, StarRenderConfig, StarTextureConfig, TemperatureScale,
    TextureRenderConfig, ToneMappingMode, ViewportEffect, read_celestia_config_file,
    read_celestia_config_str,
};
pub use eclipse::{
    AuToKmOrbit, EclipseEvent, EclipseKind, EclipseSearchParams, MeeusLunarOrbit, find_eclipses,
};
pub use loaders::{
    AssetSource, Diagnostic, DiagnosticSeverity, FsAssetSource, LoaderError, MemoryAssetSource,
};
