//! TrueType/OpenType/`.txf` font loading and R8 shelf-packed [`GlyphAtlas`] (`FR-025`).

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};

use crate::txf::{TxfFont, parse_txf};

/// Errors returned by font loading, glyph rasterization, or atlas packing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontError {
    /// Invalid TrueType/OpenType or `.txf` binary data.
    InvalidFormat(String),
    /// Font dimensions or glyph table exceeded safety caps.
    ResourceLimitExceeded(String),
    /// Glyph atlas has insufficient remaining space for a new glyph.
    AtlasFull {
        /// Requested glyph width.
        glyph_width: u32,
        /// Requested glyph height.
        glyph_height: u32,
    },
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "invalid font format: {msg}"),
            Self::ResourceLimitExceeded(msg) => write!(f, "font resource limit exceeded: {msg}"),
            Self::AtlasFull {
                glyph_width,
                glyph_height,
            } => write!(
                f,
                "glyph atlas full while packing {glyph_width}x{glyph_height} glyph"
            ),
        }
    }
}

impl Error for FontError {}

/// Metrics and normalized UV rectangle of a rasterized glyph inside a [`GlyphAtlas`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlyphMetrics {
    /// Horizontal pen advance in pixels.
    pub advance_x: f32,
    /// Horizontal bearing from pen origin to left edge of bitmap in pixels.
    pub bearing_x: f32,
    /// Vertical bearing from baseline to top edge of bitmap in pixels.
    pub bearing_y: f32,
    /// Rasterized bitmap width in pixels.
    pub width: u32,
    /// Rasterized bitmap height in pixels.
    pub height: u32,
    /// Atlas X coordinate in pixels.
    pub atlas_x: u32,
    /// Atlas Y coordinate in pixels.
    pub atlas_y: u32,
    /// Left normalized texture coordinate.
    pub u0: f32,
    /// Top normalized texture coordinate.
    pub v0: f32,
    /// Right normalized texture coordinate.
    pub u1: f32,
    /// Bottom normalized texture coordinate.
    pub v1: f32,
}

/// R8 single-channel grayscale glyph texture atlas using deterministic shelf packing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphAtlas {
    width: u32,
    height: u32,
    padding: u32,
    cursor_x: u32,
    cursor_y: u32,
    shelf_height: u32,
    pixels: Vec<u8>,
}

impl GlyphAtlas {
    /// Create an empty `width x height` R8 [`GlyphAtlas`] with 1-pixel glyph padding.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(16);
        let h = height.max(16);
        let len = usize::try_from(w)
            .ok()
            .and_then(|wu| usize::try_from(h).ok().and_then(|hu| wu.checked_mul(hu)))
            .unwrap_or(256);
        Self {
            width: w,
            height: h,
            padding: 1,
            cursor_x: 1,
            cursor_y: 1,
            shelf_height: 0,
            pixels: vec![0_u8; len],
        }
    }

    /// Atlas width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Atlas height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Raw R8 alpha coverage buffer (`width * height` bytes).
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Sample coverage value at `(x, y)`, returning `0` if out of bounds.
    #[must_use]
    pub fn pixel_at(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.pixels.get(idx).copied().unwrap_or(0)
    }

    /// Pack a `glyph_w x glyph_h` R8 bitmap into the atlas, returning `(atlas_x, atlas_y)`.
    ///
    /// # Errors
    /// Returns [`FontError::AtlasFull`] if no shelf space remains.
    pub fn pack_glyph(
        &mut self,
        glyph_w: u32,
        glyph_h: u32,
        bitmap: &[u8],
    ) -> Result<(u32, u32), FontError> {
        if glyph_w == 0 || glyph_h == 0 {
            return Ok((0, 0));
        }
        if glyph_w + self.padding * 2 > self.width || glyph_h + self.padding * 2 > self.height {
            return Err(FontError::AtlasFull {
                glyph_width: glyph_w,
                glyph_height: glyph_h,
            });
        }

        if self.cursor_x + glyph_w + self.padding > self.width {
            self.cursor_x = self.padding;
            self.cursor_y = self
                .cursor_y
                .saturating_add(self.shelf_height)
                .saturating_add(self.padding);
            self.shelf_height = 0;
        }

        if self.cursor_y + glyph_h + self.padding > self.height {
            return Err(FontError::AtlasFull {
                glyph_width: glyph_w,
                glyph_height: glyph_h,
            });
        }

        let dst_x = self.cursor_x;
        let dst_y = self.cursor_y;
        let gw = glyph_w as usize;
        let gh = glyph_h as usize;
        let aw = self.width as usize;

        for row in 0..gh {
            let src_start = row * gw;
            let dst_start = (dst_y as usize + row) * aw + dst_x as usize;
            if let (Some(src), Some(dst)) = (
                bitmap.get(src_start..src_start + gw),
                self.pixels.get_mut(dst_start..dst_start + gw),
            ) {
                dst.copy_from_slice(src);
            }
        }

        self.cursor_x = self
            .cursor_x
            .saturating_add(glyph_w)
            .saturating_add(self.padding);
        self.shelf_height = self.shelf_height.max(glyph_h);
        Ok((dst_x, dst_y))
    }
}

/// Loaded font face backed by TrueType/OpenType (`ab_glyph`), Celestia `.txf`, or built-in fallback.
#[derive(Clone, Debug)]
pub enum FontFace {
    /// TrueType (`.ttf`) or OpenType (`.otf`) outline font.
    TrueType(Arc<FontVec>),
    /// Celestia legacy `.txf` bitmap font.
    Txf(TxfFont),
    /// Deterministic procedural fallback font requiring zero external font files.
    BuiltinFallback,
}

impl FontFace {
    /// Load a TrueType or OpenType font from owned `.ttf`/`.otf` bytes.
    ///
    /// # Errors
    /// Returns [`FontError::InvalidFormat`] if the font tables are malformed.
    pub fn from_ttf_bytes(bytes: Vec<u8>) -> Result<Self, FontError> {
        let font = FontVec::try_from_vec(bytes)
            .map_err(|err| FontError::InvalidFormat(format!("invalid TTF/OTF font: {err}")))?;
        Ok(Self::TrueType(Arc::new(font)))
    }

    /// Load a Celestia `.txf` bitmap font from bytes.
    ///
    /// # Errors
    /// Returns [`FontError`] if the `.txf` header or texture payload is invalid.
    pub fn from_txf_bytes(bytes: &[u8]) -> Result<Self, FontError> {
        parse_txf(bytes).map(Self::Txf)
    }

    /// Return vertical line metrics `(ascent, descent, line_gap)` at `size_px`.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "font pixel metrics fit accurately in f32"
    )]
    pub fn line_metrics(&self, size_px: f32) -> (f32, f32, f32) {
        let px = size_px.max(4.0);
        match self {
            Self::TrueType(font) => {
                let scaled = font.as_scaled(PxScale::from(px));
                (scaled.ascent(), scaled.descent(), scaled.line_gap())
            }
            Self::Txf(txf) => (txf.max_ascent as f32, -(txf.max_descent as f32), 2.0),
            Self::BuiltinFallback => (px * 0.8, -px * 0.2, px * 0.2),
        }
    }
}

/// On-demand glyph rasterizer caching glyphs into a shared [`GlyphAtlas`].
#[derive(Clone, Debug)]
pub struct FontRasterizer {
    face: FontFace,
    atlas: GlyphAtlas,
    cache: BTreeMap<(char, u32), GlyphMetrics>,
}

impl FontRasterizer {
    /// Create a rasterizer using `face` and an R8 atlas of `atlas_width x atlas_height`.
    #[must_use]
    pub fn new(face: FontFace, atlas_width: u32, atlas_height: u32) -> Self {
        Self {
            face,
            atlas: GlyphAtlas::new(atlas_width, atlas_height),
            cache: BTreeMap::new(),
        }
    }

    /// Borrow the underlying [`FontFace`].
    #[must_use]
    pub const fn face(&self) -> &FontFace {
        &self.face
    }

    /// Borrow the underlying [`GlyphAtlas`].
    #[must_use]
    pub const fn atlas(&self) -> &GlyphAtlas {
        &self.atlas
    }

    /// Number of distinct `(char, size_px)` glyphs currently cached.
    #[must_use]
    pub fn cached_glyph_count(&self) -> usize {
        self.cache.len()
    }

    /// Rasterize (or retrieve from cache) `ch` at `size_px` pixels.
    ///
    /// Never panics on missing glyphs: unmapped code points fall back cleanly to a tofu/box glyph.
    ///
    /// # Errors
    /// Returns [`FontError::AtlasFull`] if the atlas cannot fit the new glyph.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "size_px clamped to positive u32 cache key"
    )]
    pub fn rasterize_glyph(&mut self, ch: char, size_px: f32) -> Result<GlyphMetrics, FontError> {
        let clamped_px = size_px.clamp(4.0, 256.0);
        let size_key = (clamped_px * 4.0).round() as u32;
        if let Some(&metrics) = self.cache.get(&(ch, size_key)) {
            return Ok(metrics);
        }

        let (raw_w, raw_h, advance_x, bearing_x, bearing_y, bitmap) = match &self.face {
            FontFace::TrueType(font) => rasterize_ttf_glyph(font, ch, clamped_px),
            FontFace::Txf(txf) => rasterize_txf_glyph(txf, ch),
            FontFace::BuiltinFallback => rasterize_fallback_glyph(ch, clamped_px),
        };

        let (atlas_x, atlas_y) = self.atlas.pack_glyph(raw_w, raw_h, &bitmap)?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "atlas pixel coordinates fit accurately in f32 UV coordinates"
        )]
        let (aw, ah) = (self.atlas.width() as f32, self.atlas.height() as f32);
        #[expect(
            clippy::cast_precision_loss,
            reason = "atlas pixel coordinates fit accurately in f32 UV coordinates"
        )]
        let metrics = GlyphMetrics {
            advance_x,
            bearing_x,
            bearing_y,
            width: raw_w,
            height: raw_h,
            atlas_x,
            atlas_y,
            u0: atlas_x as f32 / aw,
            v0: atlas_y as f32 / ah,
            u1: (atlas_x + raw_w) as f32 / aw,
            v1: (atlas_y + raw_h) as f32 / ah,
        };
        self.cache.insert((ch, size_key), metrics);
        Ok(metrics)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "glyph outline pixel bounds and 0..=255 coverage fit cleanly in u32/u8"
)]
fn rasterize_ttf_glyph(
    font: &FontVec,
    ch: char,
    size_px: f32,
) -> (u32, u32, f32, f32, f32, Vec<u8>) {
    let scale = PxScale::from(size_px);
    let scaled = font.as_scaled(scale);
    let glyph_id = font.glyph_id(ch);
    let advance_x = scaled.h_advance(glyph_id);
    let positioned = glyph_id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));

    let Some(outlined) = font.outline_glyph(positioned) else {
        return (0, 0, advance_x, 0.0, 0.0, Vec::new());
    };
    let bounds = outlined.px_bounds();
    let w = (bounds.width().ceil().max(0.0)) as u32;
    let h = (bounds.height().ceil().max(0.0)) as u32;
    let mut bitmap = vec![0_u8; (w as usize) * (h as usize)];
    outlined.draw(|x, y, cov| {
        if x < w && y < h {
            bitmap[(y as usize) * (w as usize) + (x as usize)] =
                (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    (w, h, advance_x, bounds.min.x, -bounds.min.y, bitmap)
}

fn rasterize_txf_glyph(txf: &TxfFont, ch: char) -> (u32, u32, f32, f32, f32, Vec<u8>) {
    let code = u16::try_from(u32::from(ch)).ok();
    let glyph = code
        .and_then(|c| txf.glyphs.get(&c))
        .or_else(|| txf.glyphs.get(&u16::from(b'?')));

    let Some(g) = glyph else {
        return rasterize_fallback_glyph(ch, 12.0);
    };

    let gw = u32::from(g.width);
    let gh = u32::from(g.height);
    let mut bitmap = vec![0_u8; (gw as usize) * (gh as usize)];
    let tw = txf.tex_width as usize;
    for row in 0..(gh as usize) {
        for col in 0..(gw as usize) {
            let sx = usize::from(g.x) + col;
            let sy = usize::from(g.y) + row;
            if let Some(&alpha) = txf.alpha_pixels.get(sy * tw + sx) {
                bitmap[row * (gw as usize) + col] = alpha;
            }
        }
    }
    (
        gw,
        gh,
        f32::from(g.advance),
        f32::from(g.x_offset),
        f32::from(g.y_offset) + f32::from(g.height),
        bitmap,
    )
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "fallback bitmap dimensions are small positive integers clamped within 4..=128"
)]
fn rasterize_fallback_glyph(ch: char, size_px: f32) -> (u32, u32, f32, f32, f32, Vec<u8>) {
    let h = (size_px.round() as u32).clamp(4, 128);
    if ch.is_whitespace() {
        return (0, 0, (h as f32) * 0.5, 0.0, 0.0, Vec::new());
    }
    let is_wide = is_wide_glyph(ch);
    let w = if is_wide {
        h
    } else {
        ((h as f32 * 0.6).round() as u32).max(3)
    };
    let mut bitmap = vec![0_u8; (w as usize) * (h as usize)];
    let wu = w as usize;
    let hu = h as usize;
    let seed = u32::from(ch);
    for row in 0..hu {
        for col in 0..wu {
            let border = row == 0 || row + 1 == hu || col == 0 || col + 1 == wu;
            let stroke = ((row ^ col) as u32).wrapping_add(seed).is_multiple_of(3);
            if border || stroke {
                bitmap[row * wu + col] = 255;
            }
        }
    }
    let advance = (w as f32) + 1.0;
    (w, h, advance, 0.0, (h as f32) * 0.8, bitmap)
}

const fn is_wide_glyph(ch: char) -> bool {
    let cp = ch as u32;
    (cp >= 0x3000 && cp <= 0x9FFF) || (cp >= 0xAC00 && cp <= 0xD7AF)
}
