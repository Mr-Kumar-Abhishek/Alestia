#![forbid(unsafe_code)]
//! Headless astronomical simulation engine (`Universe`, `Observer`, `UniversalCoord`,
//! `StarOctree`, `DSOOctree`, `DepthPartition`, `ResourceSystem`, `cel://` URLs,
//! and catalog domain models) for Alestia.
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
pub mod cel_url;
pub mod constellation;
pub mod depth_partition;
pub mod disposition;
pub mod dso;
pub mod dso_octree;
pub mod frame;
pub mod resource_system;
pub mod selection;
pub mod simulation;
pub mod star;
pub mod star_octree;
pub mod stellar_class;
pub mod timeline;
pub mod units;
pub mod universal_coord;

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
pub use cel_url::{CelUrl, CelUrlError};
pub use constellation::{CONSTELLATIONS, Constellation, parse_constellation};
pub use depth_partition::{
    DepthBufferPartition, DepthExtent, DepthInterval, RenderListEntry, RenderableType,
    build_depth_partitions, partition_depth_intervals, partition_render_list,
};
pub use disposition::{
    AUTO_STAR_CATALOG_START, CatalogNumber, DataDisposition, INVALID_INDEX,
    MAX_TYCHO_CATALOG_NUMBER,
};
pub use dso::{
    DSO_DEFAULT_ABS_MAGNITUDE, DeepSkyObject, DsoDatabase, DsoDetails, DsoType, GalaxyType,
};
pub use dso_octree::{
    DSO_OCTREE_MAG_DECAY, DSO_OCTREE_ROOT_SIZE, DSO_OCTREE_SPLIT_THRESHOLD, DsoOctree,
    DsoOctreeCloseObjectsProcessor, DsoOctreeVisibleObjectsProcessor, DsoPlane, VisibleDso,
    dso_apparent_irradiance, dso_display_brightness, dso_irradiance_scale,
};
pub use frame::{CoordinateSystem, FrameAxis, ObserverFrame, two_vector_orientation};
pub use resource_system::{
    AsyncResourceCache, ResourceCacheHandle, ResourceSystem, ResourceTraits,
};
pub use selection::{PickCandidate, PickResult, Selection, complete_names, ray_pick_nearest};
pub use simulation::{JourneyParams, MAX_TIME_SCALE, Observer, Simulation, SimulationFlags};
pub use star::{
    CrossIndexEntry, Star, StarCatalog, StarDatabase, StarDetails, StarNameDatabase,
    TYC2_MULTIPLIER, TYC3_MULTIPLIER,
};
pub use star_octree::{
    STAR_OCTREE_MAG_DECAY, STAR_OCTREE_ROOT_SIZE, STAR_OCTREE_SPLIT_THRESHOLD, StarOctree,
    StarOctreeVisibleObjectsProcessor, VisibleStar,
};
pub use stellar_class::{
    LuminosityClass, SpectralClass, StarType, StellarClass, bolometric_correction_from_temperature,
};
pub use timeline::{MAX_FRAME_DEPTH, ReferenceFrameSpec, Timeline, TimelinePhase};
pub use universal_coord::{MICRO_LY_PER_LY, UniversalCoord};
