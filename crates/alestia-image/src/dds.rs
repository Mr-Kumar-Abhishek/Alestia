//! Bounds-checked `DirectDraw` Surface (`.dds`) loader and pure-Rust DXT1/DXT3/DXT5
//! block decompressors (`FR-024`).
//!
//! Matches Celestia's `src/celimage/dds.cpp` and `test/unit/loader_validation_test.cpp`.

use alestia_util::BinaryReader;

use crate::pixel::{
    ColorSpace, Image, ImageError, PixelFormat, max_mip_levels, total_mip_chain_bytes,
};

/// 4-byte DDS magic prefix (`"DDS "`).
pub const DDS_MAGIC: &[u8; 4] = b"DDS ";
/// Maximum texture width/height accepted by the DDS loader (OOM protection).
pub const MAX_DDS_DIMENSION: u32 = 16_384;

const FOURCC_DXT1: u32 = u32::from_le_bytes(*b"DXT1");
const FOURCC_DXT3: u32 = u32::from_le_bytes(*b"DXT3");
const FOURCC_DXT5: u32 = u32::from_le_bytes(*b"DXT5");
const FOURCC_DX10: u32 = u32::from_le_bytes(*b"DX10");

const DXGI_BC1_UNORM: u32 = 71;
const DXGI_BC1_UNORM_SRGB: u32 = 72;
const DXGI_BC2_UNORM: u32 = 74;
const DXGI_BC2_UNORM_SRGB: u32 = 75;
const DXGI_BC3_UNORM: u32 = 77;
const DXGI_BC3_UNORM_SRGB: u32 = 78;
const DXGI_BC7_UNORM: u32 = 98;
const DXGI_BC7_UNORM_SRGB: u32 = 99;

/// Decode a `.dds` image buffer with strict bounds and mipmap validation.
///
/// Supports uncompressed 24/32-bit RGB/RGBA/BGR/BGRA, `FourCC` `DXT1`/`DXT3`/`DXT5`,
/// and `DX10` extended headers (`BC1`/`BC2`/`BC3`/`BC7` linear & sRGB).
///
/// # Errors
/// Returns [`ImageError`] on bad magic, invalid header size, excessive mip levels,
/// unsupported pixel format, or truncated pixel payload.
pub fn decode_dds(bytes: &[u8], default_color_space: ColorSpace) -> Result<Image, ImageError> {
    let mut r = BinaryReader::new(bytes);
    let magic = r
        .read_bytes(4)
        .map_err(|_| ImageError::InvalidFormat(String::from("DDS shorter than 4-byte magic")))?;
    if magic != DDS_MAGIC {
        return Err(ImageError::InvalidFormat(String::from(
            "missing 'DDS ' magic header",
        )));
    }

    let mut header = [0_u32; 31];
    for word in &mut header {
        *word = r.read_le_u32().map_err(|_| {
            ImageError::InvalidFormat(String::from("truncated 124-byte DDS header"))
        })?;
    }

    let header_size = header[0];
    let height = header[2];
    let width = header[3];
    let raw_mips = header[6];
    let pf_size = header[18];
    let fourcc = header[20];
    let bpp = header[21];
    let r_mask = header[22];
    let g_mask = header[23];
    let b_mask = header[24];
    let a_mask = header[25];

    if header_size != 124 || pf_size != 32 {
        return Err(ImageError::InvalidFormat(format!(
            "invalid DDS header sizes (header={header_size}, pixel_format={pf_size})"
        )));
    }
    if width == 0 || height == 0 || width > MAX_DDS_DIMENSION || height > MAX_DDS_DIMENSION {
        return Err(ImageError::ResourceLimitExceeded(format!(
            "invalid DDS dimensions {width}x{height}"
        )));
    }

    let mip_levels = raw_mips.max(1);
    let max_mips = max_mip_levels(width, height);
    if mip_levels > max_mips {
        return Err(ImageError::ResourceLimitExceeded(format!(
            "excessive DDS mip levels {mip_levels} for {width}x{height} (max {max_mips})"
        )));
    }

    let (format, color_space) = if fourcc == FOURCC_DX10 {
        let dxgi = r.read_le_u32().map_err(|_| {
            ImageError::InvalidFormat(String::from("truncated DDS DX10 extended header"))
        })?;
        // Consume remaining 16 bytes of DDS_HEADER_DXT10
        let _ = r.read_bytes(16).map_err(|_| {
            ImageError::InvalidFormat(String::from("truncated DDS DX10 extended header"))
        })?;
        map_dxgi_format(dxgi)?
    } else if fourcc != 0 {
        let fmt = match fourcc {
            FOURCC_DXT1 => PixelFormat::Dxt1,
            FOURCC_DXT3 => PixelFormat::Dxt3,
            FOURCC_DXT5 => PixelFormat::Dxt5,
            other => {
                return Err(ImageError::UnsupportedFormat(format!(
                    "unsupported DDS FourCC 0x{other:08x}"
                )));
            }
        };
        (fmt, default_color_space)
    } else {
        map_uncompressed_format(bpp, r_mask, g_mask, b_mask, a_mask, default_color_space)?
    };

    let needed = total_mip_chain_bytes(width, height, mip_levels, format)
        .ok_or_else(|| ImageError::ResourceLimitExceeded(String::from("DDS byte size overflow")))?;
    let available = r.remaining();
    if available < needed {
        return Err(ImageError::TruncatedData { needed, available });
    }
    let payload = r
        .read_bytes(needed)
        .map_err(|_| ImageError::TruncatedData { needed, available })?;

    Image::new(
        width,
        height,
        mip_levels,
        format,
        color_space,
        payload.to_vec(),
    )
}

fn map_dxgi_format(dxgi: u32) -> Result<(PixelFormat, ColorSpace), ImageError> {
    match dxgi {
        DXGI_BC1_UNORM => Ok((PixelFormat::Dxt1, ColorSpace::Linear)),
        DXGI_BC1_UNORM_SRGB => Ok((PixelFormat::Dxt1, ColorSpace::Srgb)),
        DXGI_BC2_UNORM => Ok((PixelFormat::Dxt3, ColorSpace::Linear)),
        DXGI_BC2_UNORM_SRGB => Ok((PixelFormat::Dxt3, ColorSpace::Srgb)),
        DXGI_BC3_UNORM => Ok((PixelFormat::Dxt5, ColorSpace::Linear)),
        DXGI_BC3_UNORM_SRGB => Ok((PixelFormat::Dxt5, ColorSpace::Srgb)),
        DXGI_BC7_UNORM => Ok((PixelFormat::Bc7, ColorSpace::Linear)),
        DXGI_BC7_UNORM_SRGB => Ok((PixelFormat::Bc7, ColorSpace::Srgb)),
        other => Err(ImageError::UnsupportedFormat(format!(
            "unsupported DXGI format {other}"
        ))),
    }
}

fn map_uncompressed_format(
    bpp: u32,
    r_mask: u32,
    g_mask: u32,
    b_mask: u32,
    a_mask: u32,
    default_color_space: ColorSpace,
) -> Result<(PixelFormat, ColorSpace), ImageError> {
    match bpp {
        24 if r_mask == 0x0000_00ff && g_mask == 0x0000_ff00 && b_mask == 0x00ff_0000 => {
            Ok((PixelFormat::Rgb8, default_color_space))
        }
        24 if r_mask == 0x00ff_0000 && g_mask == 0x0000_ff00 && b_mask == 0x0000_00ff => {
            Ok((PixelFormat::Bgr8, ColorSpace::Linear))
        }
        32 if r_mask == 0x0000_00ff
            && g_mask == 0x0000_ff00
            && b_mask == 0x00ff_0000
            && a_mask == 0xff00_0000 =>
        {
            Ok((PixelFormat::Rgba8, default_color_space))
        }
        32 if r_mask == 0x00ff_0000
            && g_mask == 0x0000_ff00
            && b_mask == 0x0000_00ff
            && a_mask == 0xff00_0000 =>
        {
            Ok((PixelFormat::Bgra8, ColorSpace::Linear))
        }
        8 => Ok((PixelFormat::Luma8, ColorSpace::Linear)),
        _ => Err(ImageError::UnsupportedFormat(format!(
            "unsupported uncompressed DDS format (bpp={bpp}, masks={r_mask:#x}/{g_mask:#x}/{b_mask:#x}/{a_mask:#x})"
        ))),
    }
}

/// Decompress a `DXT1`, `DXT3`, or `DXT5` surface into tightly packed `RGBA8` bytes.
///
/// # Errors
/// Returns [`ImageError`] if `format` is not DXT1/3/5 or `data` is shorter than required blocks.
pub fn decompress_dxt_surface(
    data: &[u8],
    width: u32,
    height: u32,
    format: PixelFormat,
) -> Result<Vec<u8>, ImageError> {
    let block_bytes = match format {
        PixelFormat::Dxt1 => 8_usize,
        PixelFormat::Dxt3 | PixelFormat::Dxt5 => 16_usize,
        other => {
            return Err(ImageError::UnsupportedFormat(format!(
                "{other:?} is not a DXT1/3/5 format"
            )));
        }
    };
    let w = usize::try_from(width)
        .map_err(|_| ImageError::ResourceLimitExceeded(String::from("width exceeds usize")))?;
    let h = usize::try_from(height)
        .map_err(|_| ImageError::ResourceLimitExceeded(String::from("height exceeds usize")))?;
    let blocks_x = w.div_ceil(4).max(1);
    let blocks_y = h.div_ceil(4).max(1);
    let needed = blocks_x
        .checked_mul(blocks_y)
        .and_then(|n| n.checked_mul(block_bytes))
        .ok_or_else(|| ImageError::ResourceLimitExceeded(String::from("DXT size overflow")))?;
    if data.len() < needed {
        return Err(ImageError::TruncatedData {
            needed,
            available: data.len(),
        });
    }

    let mut rgba = vec![0_u8; w * h * 4];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let offset = (by * blocks_x + bx) * block_bytes;
            let block = &data[offset..offset + block_bytes];
            let texels = match format {
                PixelFormat::Dxt1 => decompress_dxt1_block(block),
                PixelFormat::Dxt3 => decompress_dxt3_block(block),
                PixelFormat::Dxt5 => decompress_dxt5_block(block),
                _ => [[0_u8; 4]; 16],
            };
            for py in 0..4 {
                let dst_y = by * 4 + py;
                if dst_y >= h {
                    continue;
                }
                for px in 0..4 {
                    let dst_x = bx * 4 + px;
                    if dst_x >= w {
                        continue;
                    }
                    let dst = (dst_y * w + dst_x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&texels[py * 4 + px]);
                }
            }
        }
    }
    Ok(rgba)
}

fn rgb565_to_rgb8(c: u16) -> [u8; 3] {
    let r5 = ((c >> 11) & 0x1f) as u8;
    let g6 = ((c >> 5) & 0x3f) as u8;
    let b5 = (c & 0x1f) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

fn decode_dxt_color_palette(c0_raw: u16, c1_raw: u16, opaque_mode: bool) -> [[u8; 4]; 4] {
    let c0 = rgb565_to_rgb8(c0_raw);
    let c1 = rgb565_to_rgb8(c1_raw);
    let mut pal = [[0_u8; 4]; 4];
    pal[0] = [c0[0], c0[1], c0[2], 255];
    pal[1] = [c1[0], c1[1], c1[2], 255];

    if opaque_mode || c0_raw > c1_raw {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "weighted average of u8 color channels is strictly in 0..=255"
        )]
        for ch in 0..3 {
            pal[2][ch] = ((2 * u16::from(c0[ch]) + u16::from(c1[ch]) + 1) / 3) as u8;
            pal[3][ch] = ((u16::from(c0[ch]) + 2 * u16::from(c1[ch]) + 1) / 3) as u8;
        }
        pal[2][3] = 255;
        pal[3][3] = 255;
    } else {
        for ch in 0..3 {
            pal[2][ch] = u8::midpoint(c0[ch], c1[ch]);
        }
        pal[2][3] = 255;
        pal[3] = [0, 0, 0, 0];
    }
    pal
}

/// Decompress one 8-byte `DXT1` (BC1) block into 16 `RGBA8` pixels.
#[must_use]
pub fn decompress_dxt1_block(block: &[u8]) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    let pal = decode_dxt_color_palette(c0, c1, false);
    let mut out = [[0_u8; 4]; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let idx = ((indices >> (2 * i)) & 0x03) as usize;
        *slot = pal[idx];
    }
    out
}

/// Decompress one 16-byte `DXT3` (BC2) block into 16 `RGBA8` pixels.
#[must_use]
pub fn decompress_dxt3_block(block: &[u8]) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([block[8], block[9]]);
    let c1 = u16::from_le_bytes([block[10], block[11]]);
    let indices = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);
    let pal = decode_dxt_color_palette(c0, c1, true);
    let mut out = [[0_u8; 4]; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let color_idx = ((indices >> (2 * i)) & 0x03) as usize;
        let alpha_byte = block[i / 2];
        let a4 = if i.is_multiple_of(2) {
            alpha_byte & 0x0f
        } else {
            alpha_byte >> 4
        };
        let mut px = pal[color_idx];
        px[3] = (a4 << 4) | a4;
        *slot = px;
    }
    out
}

/// Decompress one 16-byte `DXT5` (BC3) block into 16 `RGBA8` pixels.
#[must_use]
pub fn decompress_dxt5_block(block: &[u8]) -> [[u8; 4]; 16] {
    let a0 = block[0];
    let a1 = block[1];
    let mut alpha_pal = [0_u8; 8];
    alpha_pal[0] = a0;
    alpha_pal[1] = a1;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "linear interpolation of u8 alpha endpoints is strictly in 0..=255"
    )]
    if a0 > a1 {
        for k in 1_u16..=6 {
            alpha_pal[usize::from(k) + 1] =
                (((7 - k) * u16::from(a0) + k * u16::from(a1) + 3) / 7) as u8;
        }
    } else {
        for k in 1_u16..=4 {
            alpha_pal[usize::from(k) + 1] =
                (((5 - k) * u16::from(a0) + k * u16::from(a1) + 2) / 5) as u8;
        }
        alpha_pal[6] = 0;
        alpha_pal[7] = 255;
    }

    let mut alpha_bits = 0_u64;
    for i in 0..6 {
        alpha_bits |= u64::from(block[2 + i]) << (8 * i);
    }

    let c0 = u16::from_le_bytes([block[8], block[9]]);
    let c1 = u16::from_le_bytes([block[10], block[11]]);
    let color_indices = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);
    let pal = decode_dxt_color_palette(c0, c1, true);

    let mut out = [[0_u8; 4]; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let c_idx = ((color_indices >> (2 * i)) & 0x03) as usize;
        let a_idx = ((alpha_bits >> (3 * i)) & 0x07) as usize;
        let mut px = pal[c_idx];
        px[3] = alpha_pal[a_idx];
        *slot = px;
    }
    out
}

#[cfg(test)]
mod tests {
    use alestia_util::BinaryWriter;

    use super::*;

    fn build_dds(width: u32, height: u32, mip_levels: u32, fourcc: u32, payload: &[u8]) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_bytes(DDS_MAGIC);
        let mut header = [0_u32; 31];
        header[0] = 124;
        header[2] = height;
        header[3] = width;
        header[6] = mip_levels;
        header[18] = 32;
        header[20] = fourcc;
        if fourcc == 0 {
            header[4] = width * 4;
            header[21] = 32;
            header[22] = 0x0000_00ff;
            header[23] = 0x0000_ff00;
            header[24] = 0x00ff_0000;
            header[25] = 0xff00_0000;
        }
        for word in header {
            w.write_le_u32(word);
        }
        w.write_bytes(payload);
        w.into_inner()
    }

    #[test]
    fn upstream_dds_loader_validation_cases() -> Result<(), String> {
        // Rejects truncated pixel data (1x1 RGBA needs 4 bytes, only 3 supplied)
        let truncated = build_dds(1, 1, 1, 0, &[1, 2, 3]);
        assert!(matches!(
            decode_dds(&truncated, ColorSpace::Srgb),
            Err(ImageError::TruncatedData {
                needed: 4,
                available: 3
            })
        ));

        // Accepts complete pixel data
        let complete = build_dds(1, 1, 1, 0, &[10, 20, 30, 255]);
        let img = decode_dds(&complete, ColorSpace::Srgb).map_err(|e| e.to_string())?;
        assert_eq!(img.width(), 1);
        assert_eq!(img.height(), 1);
        assert_eq!(img.format(), PixelFormat::Rgba8);
        assert_eq!(img.color_space(), ColorSpace::Srgb);
        assert_eq!(
            img.to_rgba8().map_err(|e| e.to_string())?,
            vec![10, 20, 30, 255]
        );

        // Rejects excessive mip levels (1x1 with 32 mips)
        let bad_mips = build_dds(1, 1, 32, 0, &[0, 0, 0, 0]);
        assert!(matches!(
            decode_dds(&bad_mips, ColorSpace::Srgb),
            Err(ImageError::ResourceLimitExceeded(_))
        ));
        Ok(())
    }

    #[test]
    fn decompresses_dxt1_dxt3_and_dxt5_blocks() -> Result<(), String> {
        // DXT1 solid red block: RGB565 red = 0xF800, c1 = 0x0000, all indices = 0
        let dxt1_block = [0x00, 0xF8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        let dds1 = build_dds(4, 4, 1, FOURCC_DXT1, &dxt1_block);
        let img1 = decode_dds(&dds1, ColorSpace::Linear).map_err(|e| e.to_string())?;
        let rgba1 = img1.to_rgba8().map_err(|e| e.to_string())?;
        assert_eq!(rgba1.len(), 64);
        assert_eq!(&rgba1[0..4], &[255, 0, 0, 255]);

        // DXT3 with 0xFF explicit alpha and green color (0x07E0)
        let mut dxt3_block = [0xFF_u8; 16];
        dxt3_block[8..16].copy_from_slice(&[0xE0, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        let dds3 = build_dds(4, 4, 1, FOURCC_DXT3, &dxt3_block);
        let rgba3 = decode_dds(&dds3, ColorSpace::Srgb)
            .and_then(|i| i.to_rgba8())
            .map_err(|e| e.to_string())?;
        assert_eq!(&rgba3[0..4], &[0, 255, 0, 255]);

        // DXT5 with alpha0=128, alpha1=0, alpha index=0, blue color (0x001F)
        let mut dxt5_block = [0_u8; 16];
        dxt5_block[0] = 128;
        dxt5_block[8..16].copy_from_slice(&[0x1F, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        let dds5 = build_dds(4, 4, 1, FOURCC_DXT5, &dxt5_block);
        let rgba5 = decode_dds(&dds5, ColorSpace::Srgb)
            .and_then(|i| i.to_rgba8())
            .map_err(|e| e.to_string())?;
        assert_eq!(&rgba5[0..4], &[0, 0, 255, 128]);
        Ok(())
    }
}
