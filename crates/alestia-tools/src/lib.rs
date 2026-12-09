#![forbid(unsafe_code)]
//! Offline CLI asset compilers, converters, and utilities for Alestia
//! (`3dstocmod`, `cmodfix`, `cmodsphere`, `xyzv2bin`, `bin2xyzv`, `spice2xyzv`,
//! `stardb`, `xindex`, and `catalog-stats`).
//!
//! # Examples
//!
//! ```
//! use alestia_tools::{CmodFormat, CmodSphereOptions, generate_cmod_sphere_bytes};
//!
//! let opts = CmodSphereOptions {
//!     slices: 12,
//!     stacks: 6,
//!     format: CmodFormat::Ascii,
//!     ..CmodSphereOptions::default()
//! };
//! let bytes = generate_cmod_sphere_bytes(&opts)?;
//! assert!(bytes.starts_with(b"#celmodel__ascii"));
//! # Ok::<(), alestia_tools::ToolError>(())
//! ```

pub mod audit;
pub mod cli;
pub mod cmod_tools;
pub mod error;
pub mod profiler;
pub mod sbom;
pub mod stardb_tools;
pub mod traj_tools;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use audit::{
    AuditFinding, TIER1_ENTRYPOINTS, TIER2_ENTRYPOINTS, WorkspaceAuditReport, audit_workspace,
};
pub use cli::run_cli;
pub use cmod_tools::{
    CmodFixOptions, CmodFormat, CmodSphereOptions, MAX_SPHERE_SLICES, MAX_SPHERE_STACKS,
    ThreeDsToCmodOptions, convert_3ds_bytes_to_cmod_bytes, convert_3ds_to_cmod, fix_cmod_bytes,
    fix_cmod_model, generate_cmod_sphere, generate_cmod_sphere_bytes, serialize_cmod,
};
pub use error::ToolError;
pub use profiler::{
    FrameBudgetSpec, LatencySummary, MAX_PROFILE_FRAMES, MAX_PROFILE_STARS, ProfileConfig,
    ProfileReport, compute_latency_summary, run_frame_budget_profile,
};
pub use sbom::{LockPackage, SbomDocument, generate_sbom_from_lockfile, parse_cargo_lock};
pub use stardb_tools::{
    StarBinaryRecord, StarDbVersion, compile_stc_to_stars_dat, dump_cross_index, dump_stars_dat,
    parse_cross_index_text, write_cross_index, write_stars_dat,
};
#[cfg(feature = "spice")]
pub use traj_tools::{build_spice_manifest, spice_orbit_to_xyzv};
pub use traj_tools::{
    Endianness, MAX_TRAJECTORY_SAMPLES, bin_to_xyzv, sample_orbit_to_xyzv, xyzv_to_bin,
};
