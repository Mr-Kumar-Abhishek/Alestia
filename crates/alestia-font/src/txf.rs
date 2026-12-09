//! Bounds-checked Celestia `.txf` (Textured Font) binary parser (`FR-025`).

use std::collections::BTreeMap;

use alestia_util::BinaryReader;

use crate::atlas::FontError;

/// 4-byte magic prefix for `.txf` textured font files (`\xfftxf`).
pub const TXF_MAGIC: &[u8; 4] = b"\xfftxf";
const TXF_ENDIAN_TAG: u32 = 0x1234_5678;
const MAX_TXF_DIMENSION: u32 = 4096;
const MAX_TXF_GLYPHS: usize = 65_536;

/// Single glyph metadata record inside a [`TxfFont`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxfGlyph {
    /// Unicode BMP code point (`u16`).
    pub codepoint: u16,
    /// Glyph bitmap width in pixels.
    pub width: u8,
    /// Glyph bitmap height in pixels.
    pub height: u8,
    /// Horizontal offset in pixels.
    pub x_offset: i8,
    /// Vertical offset in pixels.
    pub y_offset: i8,
    /// Horizontal advance in pixels.
    pub advance: i8,
    /// X origin inside the `.txf` atlas texture.
    pub x: u16,
    /// Y origin inside the `.txf` atlas texture.
    pub y: u16,
}

/// Decoded `.txf` bitmap font with R8 alpha atlas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxfFont {
    /// Atlas texture width in pixels.
    pub tex_width: u32,
    /// Atlas texture height in pixels.
    pub tex_height: u32,
    /// Maximum glyph ascent in pixels.
    pub max_ascent: i32,
    /// Maximum glyph descent in pixels.
    pub max_descent: i32,
    /// Glyph lookup table keyed by BMP code point.
    pub glyphs: BTreeMap<u16, TxfGlyph>,
    /// Unpacked R8 alpha texture (`tex_width * tex_height` bytes).
    pub alpha_pixels: Vec<u8>,
}

/// Parse a binary `.txf` font buffer (little-endian or big-endian, byte or 1-bit bitmap format).
///
/// # Errors
/// Returns [`FontError`] on bad magic, invalid endianness tag, excessive dimensions/glyphs,
/// or truncated payload.
#[expect(
    clippy::too_many_lines,
    reason = "sequential binary header, glyph metrics table, and bitmap unpacking share one reader pass"
)]
pub fn parse_txf(bytes: &[u8]) -> Result<TxfFont, FontError> {
    let mut r = BinaryReader::new(bytes);
    let magic = r
        .read_bytes(4)
        .map_err(|_| FontError::InvalidFormat(String::from("TXF shorter than 4-byte magic")))?;
    if magic != TXF_MAGIC {
        return Err(FontError::InvalidFormat(String::from(
            "invalid TXF magic header",
        )));
    }

    let endian_raw = r
        .read_le_u32()
        .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF header")))?;
    let little_endian = if endian_raw == TXF_ENDIAN_TAG {
        true
    } else if endian_raw.swap_bytes() == TXF_ENDIAN_TAG {
        false
    } else {
        return Err(FontError::InvalidFormat(format!(
            "unrecognized TXF endianness tag 0x{endian_raw:08x}"
        )));
    };

    let format = read_u32(&mut r, little_endian)?;
    let tex_width = read_u32(&mut r, little_endian)?;
    let tex_height = read_u32(&mut r, little_endian)?;
    let max_ascent = read_i32(&mut r, little_endian)?;
    let max_descent = read_i32(&mut r, little_endian)?;
    let num_glyphs_u32 = read_u32(&mut r, little_endian)?;

    if tex_width == 0
        || tex_height == 0
        || tex_width > MAX_TXF_DIMENSION
        || tex_height > MAX_TXF_DIMENSION
    {
        return Err(FontError::ResourceLimitExceeded(format!(
            "TXF texture dimensions {tex_width}x{tex_height} out of bounds"
        )));
    }
    let num_glyphs = usize::try_from(num_glyphs_u32).unwrap_or(usize::MAX);
    if num_glyphs > MAX_TXF_GLYPHS {
        return Err(FontError::ResourceLimitExceeded(format!(
            "TXF glyph count {num_glyphs} exceeds limit {MAX_TXF_GLYPHS}"
        )));
    }

    let mut glyphs = BTreeMap::new();
    for _ in 0..num_glyphs {
        let codepoint = read_u16(&mut r, little_endian)?;
        let width = r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?;
        let height = r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?;
        let x_offset = i8::from_le_bytes([r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?]);
        let y_offset = i8::from_le_bytes([r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?]);
        let advance = i8::from_le_bytes([r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?]);
        let _pad = r
            .read_u8()
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF glyph table")))?;
        let x = read_u16(&mut r, little_endian)?;
        let y = read_u16(&mut r, little_endian)?;

        glyphs.insert(
            codepoint,
            TxfGlyph {
                codepoint,
                width,
                height,
                x_offset,
                y_offset,
                advance,
                x,
                y,
            },
        );
    }

    let w = usize::try_from(tex_width).unwrap_or(0);
    let h = usize::try_from(tex_height).unwrap_or(0);
    let pixel_count = w
        .checked_mul(h)
        .ok_or_else(|| FontError::ResourceLimitExceeded(String::from("TXF pixel overflow")))?;

    let alpha_pixels = match format {
        0 => r
            .read_bytes(pixel_count)
            .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF byte texture")))?
            .to_vec(),
        1 => {
            let stride = w.div_ceil(8);
            let packed = r
                .read_bytes(stride * h)
                .map_err(|_| FontError::InvalidFormat(String::from("truncated TXF bitmap")))?;
            let mut out = vec![0_u8; pixel_count];
            for row in 0..h {
                for col in 0..w {
                    let byte = packed[row * stride + (col / 8)];
                    if (byte & (1_u8 << (col % 8))) != 0 {
                        out[row * w + col] = 255;
                    }
                }
            }
            out
        }
        other => {
            return Err(FontError::InvalidFormat(format!(
                "unsupported TXF texture format {other}"
            )));
        }
    };

    Ok(TxfFont {
        tex_width,
        tex_height,
        max_ascent,
        max_descent,
        glyphs,
        alpha_pixels,
    })
}

fn read_u16(r: &mut BinaryReader<'_>, le: bool) -> Result<u16, FontError> {
    let res = if le { r.read_le_u16() } else { r.read_be_u16() };
    res.map_err(|_| FontError::InvalidFormat(String::from("truncated TXF u16")))
}

fn read_u32(r: &mut BinaryReader<'_>, le: bool) -> Result<u32, FontError> {
    let res = if le { r.read_le_u32() } else { r.read_be_u32() };
    res.map_err(|_| FontError::InvalidFormat(String::from("truncated TXF u32")))
}

fn read_i32(r: &mut BinaryReader<'_>, le: bool) -> Result<i32, FontError> {
    let res = if le { r.read_le_i32() } else { r.read_be_i32() };
    res.map_err(|_| FontError::InvalidFormat(String::from("truncated TXF i32")))
}
