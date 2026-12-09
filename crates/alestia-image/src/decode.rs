//! Unified PNG, JPEG, DDS, and feature-gated AVIF image decoders (`FR-024`).

use std::io::Cursor;

use image::{DynamicImage, ImageFormat as ExternalImageFormat, ImageReader};

use crate::dds::{DDS_MAGIC, decode_dds};
use crate::pixel::{ColorSpace, Image, ImageError, PixelFormat};

/// Container format recognized by [`detect_format`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// Portable Network Graphics (`.png`).
    Png,
    /// JPEG / JFIF (`.jpg`/`.jpeg`).
    Jpeg,
    /// `DirectDraw` Surface (`.dds`).
    Dds,
    /// AV1 Image File Format (`.avif`).
    Avif,
}

/// Sniff the [`ImageFormat`] from leading magic bytes.
#[must_use]
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(DDS_MAGIC) {
        Some(ImageFormat::Dds)
    } else if is_avif_header(bytes) {
        Some(ImageFormat::Avif)
    } else {
        None
    }
}

fn is_avif_header(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
}

/// Auto-detect and decode a PNG, JPEG, DDS, or (with `avif` feature) AVIF image buffer.
///
/// # Errors
/// Returns [`ImageError`] if the format is unrecognized, disabled, or corrupt.
pub fn decode_image(bytes: &[u8], color_space: ColorSpace) -> Result<Image, ImageError> {
    match detect_format(bytes) {
        Some(ImageFormat::Png) => decode_png(bytes, color_space),
        Some(ImageFormat::Jpeg) => decode_jpeg(bytes, color_space),
        Some(ImageFormat::Dds) => decode_dds(bytes, color_space),
        Some(ImageFormat::Avif) => decode_avif_dispatch(bytes, color_space),
        None => Err(ImageError::UnsupportedFormat(String::from(
            "unrecognized image signature",
        ))),
    }
}

/// Decode a PNG buffer with explicit [`ColorSpace`] metadata.
///
/// # Errors
/// Returns [`ImageError::Decode`] if the PNG stream is malformed.
pub fn decode_png(bytes: &[u8], color_space: ColorSpace) -> Result<Image, ImageError> {
    let reader = ImageReader::with_format(Cursor::new(bytes), ExternalImageFormat::Png);
    let dyn_img = reader
        .decode()
        .map_err(|err| ImageError::Decode(format!("PNG decode failed: {err}")))?;
    dynamic_image_to_alestia(dyn_img, color_space)
}

/// Decode a JPEG buffer with explicit [`ColorSpace`] metadata.
///
/// # Errors
/// Returns [`ImageError::Decode`] if the JPEG stream is malformed.
pub fn decode_jpeg(bytes: &[u8], color_space: ColorSpace) -> Result<Image, ImageError> {
    let reader = ImageReader::with_format(Cursor::new(bytes), ExternalImageFormat::Jpeg);
    let dyn_img = reader
        .decode()
        .map_err(|err| ImageError::Decode(format!("JPEG decode failed: {err}")))?;
    dynamic_image_to_alestia(dyn_img, color_space)
}

#[cfg(feature = "avif")]
fn decode_avif_dispatch(bytes: &[u8], _color_space: ColorSpace) -> Result<Image, ImageError> {
    if !is_avif_header(bytes) {
        return Err(ImageError::InvalidFormat(String::from(
            "missing ISOBMFF ftyp/avif header",
        )));
    }
    Err(ImageError::UnsupportedFormat(String::from(
        "AVIF bitstream decoding requires a native AV1 decoder backend",
    )))
}

#[cfg(not(feature = "avif"))]
fn decode_avif_dispatch(_bytes: &[u8], _color_space: ColorSpace) -> Result<Image, ImageError> {
    Err(ImageError::UnsupportedFormat(String::from(
        "AVIF support requires enabling the 'avif' Cargo feature",
    )))
}

fn dynamic_image_to_alestia(
    dyn_img: DynamicImage,
    color_space: ColorSpace,
) -> Result<Image, ImageError> {
    let (width, height) = (dyn_img.width(), dyn_img.height());
    let (format, data) = match dyn_img {
        DynamicImage::ImageLuma8(buf) => (PixelFormat::Luma8, buf.into_raw()),
        DynamicImage::ImageLumaA8(buf) => (PixelFormat::LumaAlpha8, buf.into_raw()),
        DynamicImage::ImageRgb8(buf) => (PixelFormat::Rgb8, buf.into_raw()),
        DynamicImage::ImageRgba8(buf) => (PixelFormat::Rgba8, buf.into_raw()),
        other => (PixelFormat::Rgba8, other.into_rgba8().into_raw()),
    };
    Image::new(width, height, 1, format, color_space, data)
}

#[cfg(test)]
mod tests {
    use image::{RgbImage, RgbaImage};

    use super::*;

    #[test]
    fn decodes_png_rgb_rgba_and_jpeg_with_colorspace_metadata() -> Result<(), String> {
        // Encode RGBA PNG in memory
        let rgba_src = RgbaImage::from_fn(2, 2, |x, y| {
            #[expect(clippy::cast_possible_truncation, reason = "2x2 coordinates fit in u8")]
            let px = image::Rgba([(x * 100) as u8, (y * 100) as u8, 50, 128]);
            px
        });
        let mut png_bytes = Vec::new();
        rgba_src
            .write_to(&mut Cursor::new(&mut png_bytes), ExternalImageFormat::Png)
            .map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&png_bytes), Some(ImageFormat::Png));
        let decoded_png = decode_image(&png_bytes, ColorSpace::Srgb).map_err(|e| e.to_string())?;
        assert_eq!(decoded_png.width(), 2);
        assert_eq!(decoded_png.height(), 2);
        assert_eq!(decoded_png.format(), PixelFormat::Rgba8);
        assert_eq!(decoded_png.color_space(), ColorSpace::Srgb);
        assert_eq!(decoded_png.data()[3], 128);

        // Encode RGB JPEG in memory (linear normal/height map test)
        let jpeg_rgb = RgbImage::from_pixel(4, 4, image::Rgb([128, 128, 255]));
        let mut jpg_bytes = Vec::new();
        jpeg_rgb
            .write_to(&mut Cursor::new(&mut jpg_bytes), ExternalImageFormat::Jpeg)
            .map_err(|e| e.to_string())?;

        assert_eq!(detect_format(&jpg_bytes), Some(ImageFormat::Jpeg));
        let decoded_jpg =
            decode_image(&jpg_bytes, ColorSpace::Linear).map_err(|e| e.to_string())?;
        assert_eq!(decoded_jpg.width(), 4);
        assert_eq!(decoded_jpg.height(), 4);
        assert_eq!(decoded_jpg.format(), PixelFormat::Rgb8);
        assert_eq!(decoded_jpg.color_space(), ColorSpace::Linear);
        assert_eq!(decoded_jpg.to_rgba8().map_err(|e| e.to_string())?.len(), 64);

        // AVIF magic detected cleanly
        let avif_hdr = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00";
        assert_eq!(detect_format(avif_hdr), Some(ImageFormat::Avif));
        assert!(decode_image(avif_hdr, ColorSpace::Srgb).is_err());
        Ok(())
    }
}
