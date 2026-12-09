#![forbid(unsafe_code)]
//! TrueType/OpenType/`.txf` glyph rasterization, R8 atlas packing, and LTR/RTL text layout for Alestia.
//!
//! # Examples
//!
//! ```
//! use alestia_font::{FontFace, FontRasterizer, layout_text};
//! use alestia_util::LayoutDirection;
//!
//! let mut raster = FontRasterizer::new(FontFace::BuiltinFallback, 256, 256);
//! let layout = layout_text(&mut raster, "α Cen", 14.0, LayoutDirection::Ltr)?;
//! assert_eq!(layout.glyphs.len(), 5);
//! assert!(layout.bounds.width > 0.0);
//! # Ok::<(), alestia_font::FontError>(())
//! ```

pub mod atlas;
pub mod layout;
pub mod txf;

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[alestia_util::CRATE_VERSION];

pub use atlas::{FontError, FontFace, FontRasterizer, GlyphAtlas, GlyphMetrics};
pub use layout::{PositionedGlyph, TextBounds, TextLayout, layout_text};
pub use txf::{TXF_MAGIC, TxfFont, TxfGlyph, parse_txf};
