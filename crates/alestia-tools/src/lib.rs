#![forbid(unsafe_code)]
//! Offline CLI asset compilers, converters, and utilities for Alestia
//! (`3dstocmod`, `cmodfix`, `cmodsphere`, `catalog-stats`, and upcoming Sprint 12 tools).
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

pub mod cli;
pub mod cmod_tools;
pub mod error;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use cli::run_cli;
pub use cmod_tools::{
    CmodFixOptions, CmodFormat, CmodSphereOptions, MAX_SPHERE_SLICES, MAX_SPHERE_STACKS,
    ThreeDsToCmodOptions, convert_3ds_bytes_to_cmod_bytes, convert_3ds_to_cmod, fix_cmod_bytes,
    fix_cmod_model, generate_cmod_sphere, generate_cmod_sphere_bytes, serialize_cmod,
};
pub use error::ToolError;
