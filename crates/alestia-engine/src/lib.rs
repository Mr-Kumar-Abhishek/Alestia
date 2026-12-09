#![forbid(unsafe_code)]
//! Headless astronomical simulation engine (`Universe`, `Observer`, Octrees, `DepthPartition`,
//! catalog domain models) for Alestia.
//!
//! # Examples
//!
//! ```
//! use alestia_engine::{LuminosityClass, SpectralClass, StellarClass, parse_constellation};
//!
//! let sun = StellarClass::parse("G2V");
//! assert_eq!(sun.spectral_class(), SpectralClass::G);
//! assert_eq!(sun.subclass(), 2);
//! assert_eq!(sun.luminosity_class(), LuminosityClass::V);
//!
//! assert_eq!(parse_constellation("Canis Majoris"), ("CMa", ""));
//! ```

pub mod asterism;
pub mod body;
pub mod boundaries;
pub mod category;
pub mod constellation;
pub mod disposition;
pub mod dso;
pub mod star;
pub mod stellar_class;
pub mod timeline;
pub mod units;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[
    alestia_astro::CRATE_VERSION,
    alestia_ephem::CRATE_VERSION,
    alestia_math::CRATE_VERSION,
    alestia_util::CRATE_VERSION,
];

pub use asterism::{Asterism, AsterismChain, AsterismList};
pub use body::{
    AltSurface, Atmosphere, Body, BodyClassification, BodyFlags, Location, RingSystem,
    SolarSystemCatalog, Surface,
};
pub use boundaries::{BOUNDARIES_DRAW_DISTANCE, BoundaryChain, ConstellationBoundaries};
pub use category::{CategoryObject, UserCategory, UserCategoryId, UserCategoryManager};
pub use constellation::{CONSTELLATIONS, Constellation, parse_constellation};
pub use disposition::{
    AUTO_STAR_CATALOG_START, CatalogNumber, DataDisposition, INVALID_INDEX,
    MAX_TYCHO_CATALOG_NUMBER,
};
pub use dso::{
    DSO_DEFAULT_ABS_MAGNITUDE, DeepSkyObject, DsoDatabase, DsoDetails, DsoType, GalaxyType,
};
pub use star::{
    CrossIndexEntry, Star, StarCatalog, StarDatabase, StarDetails, StarNameDatabase,
    TYC2_MULTIPLIER, TYC3_MULTIPLIER,
};
pub use stellar_class::{
    LuminosityClass, SpectralClass, StarType, StellarClass, bolometric_correction_from_temperature,
};
pub use timeline::{MAX_FRAME_DEPTH, ReferenceFrameSpec, Timeline, TimelinePhase};
