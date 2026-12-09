//! Core pixel formats, color-space metadata, and decoded [`Image`] buffer (`FR-024`).

use std::error::Error;
use std::fmt;

use crate::dds::decompress_dxt_surface;

/// Color-space interpretation attached to an [`Image`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    /// Gamma-encoded sRGB color data (albedo, diffuse, UI sprites).
    #[default]
    Srgb,
    /// Linear-light data (normal maps, specular masks, height/bump maps).
    Linear,
}

/// Supported pixel and block-compressed texture formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// 8-bit grayscale (`1` byte/pixel).
    Luma8,
    /// 8-bit grayscale + alpha (`2` bytes/pixel).
    LumaAlpha8,
    /// 24-bit RGB (`3` bytes/pixel).
    Rgb8,
    /// 32-bit RGBA (`4` bytes/pixel).
    Rgba8,
    /// 24-bit BGR (`3` bytes/pixel).
    Bgr8,
    /// 32-bit BGRA (`4` bytes/pixel).
    Bgra8,
    /// S3TC DXT1 / BC1 block compression (`8` bytes per 4x4 block).
    Dxt1,
    /// S3TC DXT3 / BC2 block compression (`16` bytes per 4x4 block).
    Dxt3,
    /// S3TC DXT5 / BC3 block compression (`16` bytes per 4x4 block).
    Dxt5,
    /// BPTC BC7 block compression (`16` bytes per 4x4 block).
    Bc7,
}

impl PixelFormat {
    /// Return `true` for 4x4 block-compressed formats.
    #[must_use]
    pub const fn is_compressed(self) -> bool {
        matches!(self, Self::Dxt1 | Self::Dxt3 | Self::Dxt5 | Self::Bc7)
    }

    /// Bytes per pixel for uncompressed formats, or `None` for block-compressed formats.
    #[must_use]
    pub const fn bytes_per_pixel(self) -> Option<usize> {
        match self {
            Self::Luma8 => Some(1),
            Self::LumaAlpha8 => Some(2),
            Self::Rgb8 | Self::Bgr8 => Some(3),
            Self::Rgba8 | Self::Bgra8 => Some(4),
            Self::Dxt1 | Self::Dxt3 | Self::Dxt5 | Self::Bc7 => None,
        }
    }

    /// Bytes per 4x4 block for compressed formats, or `None` for uncompressed formats.
    #[must_use]
    pub const fn block_bytes(self) -> Option<usize> {
        match self {
            Self::Dxt1 => Some(8),
            Self::Dxt3 | Self::Dxt5 | Self::Bc7 => Some(16),
            Self::Luma8
            | Self::LumaAlpha8
            | Self::Rgb8
            | Self::Rgba8
            | Self::Bgr8
            | Self::Bgra8 => None,
        }
    }

    /// Compute the exact byte size of a single mip level with dimensions `width x height`.
    #[must_use]
    pub fn mip_byte_size(self, width: u32, height: u32) -> Option<usize> {
        let w = usize::try_from(width).ok()?;
        let h = usize::try_from(height).ok()?;
        if let Some(block) = self.block_bytes() {
            let bw = w.div_ceil(4).max(1);
            let bh = h.div_ceil(4).max(1);
            bw.checked_mul(bh)?.checked_mul(block)
        } else {
            let bpp = self.bytes_per_pixel()?;
            w.checked_mul(h)?.checked_mul(bpp)
        }
    }
}

/// Errors returned by image and virtual-texture decoders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Input magic, header, or syntax is malformed.
    InvalidFormat(String),
    /// Pixel payload ended before all mip levels could be read.
    TruncatedData {
        /// Bytes required by header dimensions and format.
        needed: usize,
        /// Bytes actually available.
        available: usize,
    },
    /// Format or feature variant is not supported.
    UnsupportedFormat(String),
    /// Dimensions, mip count, or virtual texture split exceeded safe bounds.
    ResourceLimitExceeded(String),
    /// Underlying codec error (PNG/JPEG/AVIF).
    Decode(String),
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "invalid image format: {msg}"),
            Self::TruncatedData { needed, available } => {
                write!(
                    f,
                    "truncated image data: needed {needed} bytes, got {available}"
                )
            }
            Self::UnsupportedFormat(msg) => write!(f, "unsupported image format: {msg}"),
            Self::ResourceLimitExceeded(msg) => write!(f, "image resource limit exceeded: {msg}"),
            Self::Decode(msg) => write!(f, "image decode error: {msg}"),
        }
    }
}

impl Error for ImageError {}

/// Decoded 2D texture with explicit [`PixelFormat`], [`ColorSpace`], and mipmap chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    mip_levels: u32,
    format: PixelFormat,
    color_space: ColorSpace,
    data: Vec<u8>,
}

impl Image {
    /// Construct a validated [`Image`], verifying that `data` covers all declared mip levels.
    ///
    /// # Errors
    /// Returns [`ImageError`] if dimensions are zero, mip count is invalid, or `data` is too short.
    pub fn new(
        width: u32,
        height: u32,
        mip_levels: u32,
        format: PixelFormat,
        color_space: ColorSpace,
        data: Vec<u8>,
    ) -> Result<Self, ImageError> {
        if width == 0 || height == 0 || mip_levels == 0 {
            return Err(ImageError::InvalidFormat(String::from(
                "image width, height, and mip_levels must be >= 1",
            )));
        }
        let needed = total_mip_chain_bytes(width, height, mip_levels, format).ok_or_else(|| {
            ImageError::ResourceLimitExceeded(String::from("mip chain size overflow"))
        })?;
        if data.len() < needed {
            return Err(ImageError::TruncatedData {
                needed,
                available: data.len(),
            });
        }
        Ok(Self {
            width,
            height,
            mip_levels,
            format,
            color_space,
            data,
        })
    }

    /// Base-level image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Base-level image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Number of mipmap levels stored in `data` (`>= 1`).
    #[must_use]
    pub const fn mip_levels(&self) -> u32 {
        self.mip_levels
    }

    /// Stored [`PixelFormat`].
    #[must_use]
    pub const fn format(&self) -> PixelFormat {
        self.format
    }

    /// Color-space metadata (`Srgb` vs `Linear`).
    #[must_use]
    pub const fn color_space(&self) -> ColorSpace {
        self.color_space
    }

    /// Raw pixel/block buffer across all mip levels.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Dimensions `(width, height)` of mip `level`.
    #[must_use]
    pub fn mip_dimensions(&self, level: u32) -> Option<(u32, u32)> {
        if level >= self.mip_levels {
            return None;
        }
        let w = (self.width >> level.min(31)).max(1);
        let h = (self.height >> level.min(31)).max(1);
        Some((w, h))
    }

    /// Borrow the raw bytes for mip `level` (`0` is base resolution).
    #[must_use]
    pub fn mip_slice(&self, level: u32) -> Option<&[u8]> {
        if level >= self.mip_levels {
            return None;
        }
        let mut offset = 0_usize;
        for lv in 0..=level {
            let w = (self.width >> lv.min(31)).max(1);
            let h = (self.height >> lv.min(31)).max(1);
            let size = self.format.mip_byte_size(w, h)?;
            if lv == level {
                return self.data.get(offset..offset + size);
            }
            offset = offset.checked_add(size)?;
        }
        None
    }

    /// Decode base mip level (`0`) into tightly packed 32-bit `RGBA8` pixels.
    ///
    /// Decompresses `DXT1`, `DXT3`, and `DXT5` in pure Rust and converts RGB/BGR/BGRA/Luma.
    ///
    /// # Errors
    /// Returns [`ImageError::UnsupportedFormat`] for `BC7` (GPU-only) or truncated data.
    pub fn to_rgba8(&self) -> Result<Vec<u8>, ImageError> {
        let base = self.mip_slice(0).ok_or(ImageError::TruncatedData {
            needed: 1,
            available: self.data.len(),
        })?;
        let pixel_count = usize::try_from(self.width)
            .ok()
            .and_then(|w| {
                usize::try_from(self.height)
                    .ok()
                    .and_then(|h| w.checked_mul(h))
            })
            .ok_or_else(|| {
                ImageError::ResourceLimitExceeded(String::from("pixel count overflow"))
            })?;

        match self.format {
            PixelFormat::Rgba8 => Ok(base.to_vec()),
            PixelFormat::Rgb8 => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                let (pixels, _) = base.as_chunks::<3>();
                for px in pixels {
                    out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
                Ok(out)
            }
            PixelFormat::Bgr8 => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                let (pixels, _) = base.as_chunks::<3>();
                for px in pixels {
                    out.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
                Ok(out)
            }
            PixelFormat::Bgra8 => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                let (pixels, _) = base.as_chunks::<4>();
                for px in pixels {
                    out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
                Ok(out)
            }
            PixelFormat::Luma8 => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                for &g in base {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
                Ok(out)
            }
            PixelFormat::LumaAlpha8 => {
                let mut out = Vec::with_capacity(pixel_count * 4);
                let (pixels, _) = base.as_chunks::<2>();
                for px in pixels {
                    out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                }
                Ok(out)
            }
            PixelFormat::Dxt1 | PixelFormat::Dxt3 | PixelFormat::Dxt5 => {
                decompress_dxt_surface(base, self.width, self.height, self.format)
            }
            PixelFormat::Bc7 => Err(ImageError::UnsupportedFormat(String::from(
                "CPU RGBA8 decompression for BC7 is not implemented",
            ))),
        }
    }
}

/// Compute the maximum valid mipmap level count for a `width x height` image (`floor(log2(max)) + 1`).
#[must_use]
pub const fn max_mip_levels(width: u32, height: u32) -> u32 {
    let max_dim = if width > height { width } else { height };
    if max_dim == 0 {
        0
    } else {
        32 - max_dim.leading_zeros()
    }
}

/// Compute total bytes required across `mip_levels` starting from `width x height`.
#[must_use]
pub fn total_mip_chain_bytes(
    width: u32,
    height: u32,
    mip_levels: u32,
    format: PixelFormat,
) -> Option<usize> {
    let mut total = 0_usize;
    for lv in 0..mip_levels {
        let w = (width >> lv.min(31)).max(1);
        let h = (height >> lv.min(31)).max(1);
        total = total.checked_add(format.mip_byte_size(w, h)?)?;
    }
    Some(total)
}
