#![forbid(unsafe_code)]
//! Texture and image decoders (PNG, JPEG, DDS DXT1/3/5, optional AVIF) and `.ctx`
//! Virtual Texture tile resolver/cache for Alestia.
//!
//! # Examples
//!
//! ```
//! use std::path::Path;
//! use alestia_image::{ColorSpace, TileCoord, parse_virtual_texture_ctx};
//!
//! let ctx = r#"VirtualTexture { ImageDirectory "earth" BaseSplit 0 TileSize 512 }"#;
//! let spec = parse_virtual_texture_ctx(ctx, Path::new("textures"), ColorSpace::Srgb)?;
//! let path = spec.tile_path(TileCoord { lod: 1, u: 2, v: 1 });
//! assert!(path.is_some());
//! # Ok::<(), alestia_image::ImageError>(())
//! ```

pub mod dds;
pub mod decode;
pub mod pixel;
pub mod virtual_tex;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[alestia_util::CRATE_VERSION];

pub use dds::{
    DDS_MAGIC, MAX_DDS_DIMENSION, decode_dds, decompress_dxt_surface, decompress_dxt1_block,
    decompress_dxt3_block, decompress_dxt5_block,
};
pub use decode::{ImageFormat, decode_image, decode_jpeg, decode_png, detect_format};
pub use pixel::{
    ColorSpace, Image, ImageError, PixelFormat, max_mip_levels, total_mip_chain_bytes,
};
pub use virtual_tex::{
    MAX_BASE_SPLIT, MAX_RESOLUTION_LEVELS, MIN_TILE_SIZE, TileCoord, TileState,
    VirtualTextureCache, VirtualTextureSpec, parse_virtual_texture_ctx,
};
