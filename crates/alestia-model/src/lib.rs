#![forbid(unsafe_code)]
//! 3D mesh and material loaders (CMOD ASCII/binary and bounds-checked 3DS) for Alestia.
//!
//! # Examples
//!
//! ```
//! use alestia_model::{load_cmod_ascii, write_cmod_binary, load_cmod_binary};
//!
//! let ascii = "#celmodel__ascii\nmesh\nvertexdesc\nposition f3\nend_vertexdesc\nvertices 3\n0 0 0\n1 0 0\n0 1 0\ntrilist -1 3\n0 1 2\nend_mesh\n";
//! let model = load_cmod_ascii(ascii)?;
//! let binary = write_cmod_binary(&model)?;
//! let roundtrip = load_cmod_binary(&binary)?;
//! assert_eq!(model, roundtrip);
//! # Ok::<(), alestia_model::ModelError>(())
//! ```

pub mod cmod;
pub mod m3ds;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] =
    &[alestia_math::CRATE_VERSION, alestia_util::CRATE_VERSION];

pub use cmod::{
    BlendMode, CMOD_HEADER_ASCII, CMOD_HEADER_BINARY, CmodColor, CmodMaterial, CmodMesh, CmodModel,
    ModelError, PrimitiveGroup, PrimitiveGroupType, TextureSemantic, VertexAttribute,
    VertexAttributeFormat, VertexAttributeSemantic, VertexDescription, load_cmod, load_cmod_ascii,
    load_cmod_binary, write_cmod_ascii, write_cmod_binary,
};
pub use m3ds::{
    M3dColor, M3dMaterial, M3dMaterialGroup, M3dModel, M3dScene, M3dTriangleMesh, load_3ds,
    validate_face_indices,
};
