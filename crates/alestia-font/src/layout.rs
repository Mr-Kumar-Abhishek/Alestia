//! Deterministic LTR and RTL text shaping and bounding-box layout engine (`FR-025`).
//!
//! Supports Latin, Greek (`α`, `Ω`, superscripts), CJK, and bidirectional RTL scripts
//! (Hebrew/Arabic) honoring [`LayoutDirection`].

use alestia_util::LayoutDirection;

use crate::atlas::{FontError, FontRasterizer, GlyphMetrics};

/// Single positioned glyph emitted by [`layout_text`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedGlyph {
    /// Original Unicode scalar value.
    pub ch: char,
    /// Horizontal pen origin in pixels (`>= 0.0`).
    pub x: f32,
    /// Baseline Y coordinate in pixels (increases downward per line).
    pub y: f32,
    /// Rasterized atlas metrics and UV coordinates.
    pub metrics: GlyphMetrics,
}

/// Overall bounding box computed for a laid-out text block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBounds {
    /// Maximum line width in pixels.
    pub width: f32,
    /// Total height across all lines in pixels.
    pub height: f32,
    /// Font ascent in pixels.
    pub ascent: f32,
    /// Font descent in pixels (typically negative).
    pub descent: f32,
    /// Number of laid-out lines.
    pub line_count: usize,
}

/// Complete output of [`layout_text`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    /// Positioned glyphs in visual left-to-right drawing order.
    pub glyphs: Vec<PositionedGlyph>,
    /// Deterministic bounding box.
    pub bounds: TextBounds,
    /// Effective base layout direction.
    pub direction: LayoutDirection,
}

/// Lay out `text` at `size_px` using `rasterizer` in either LTR or RTL base direction.
///
/// Visual ordering follows a lightweight deterministic Unicode Bidi algorithm:
/// - In `Ltr` mode, RTL runs (Hebrew/Arabic) are reversed visually within the line.
/// - In `Rtl` mode, lines are laid out right-to-left (visual order reversed) while keeping
///   embedded LTR runs (ASCII/Greek/digits) readable left-to-right.
///
/// # Errors
/// Returns [`FontError`] if the glyph atlas overflows while rasterizing glyphs.
pub fn layout_text(
    rasterizer: &mut FontRasterizer,
    text: &str,
    size_px: f32,
    direction: LayoutDirection,
) -> Result<TextLayout, FontError> {
    let (ascent, descent, line_gap) = rasterizer.face().line_metrics(size_px);
    let line_height = (ascent - descent + line_gap).max(size_px);

    let mut glyphs = Vec::new();
    let mut max_width = 0.0_f32;
    let mut line_count = 0_usize;

    for (line_idx, line) in text.split('\n').enumerate() {
        line_count = line_idx + 1;
        #[expect(
            clippy::cast_precision_loss,
            reason = "line index fits accurately in f32"
        )]
        let baseline_y = ascent + (line_idx as f32) * line_height;
        let ordered = reorder_line_visual(line, direction);

        let mut pen_x = 0.0_f32;
        for ch in ordered {
            let metrics = rasterizer.rasterize_glyph(ch, size_px)?;
            glyphs.push(PositionedGlyph {
                ch,
                x: pen_x,
                y: baseline_y,
                metrics,
            });
            pen_x += metrics.advance_x;
        }
        max_width = max_width.max(pen_x);
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "line count fits accurately in f32"
    )]
    let total_height = if line_count == 0 {
        0.0
    } else {
        (line_count as f32) * line_height
    };

    Ok(TextLayout {
        glyphs,
        bounds: TextBounds {
            width: max_width,
            height: total_height,
            ascent,
            descent,
            line_count,
        },
        direction,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharDir {
    Ltr,
    Rtl,
    Neutral,
}

fn classify_bidi(ch: char) -> CharDir {
    let cp = ch as u32;
    // Hebrew (0590..=05FF), Arabic (0600..=06FF, 0750..=077F, 08A0..=08FF, FB50..=FDFF, FE70..=FEFF)
    if (0x0590..=0x05FF).contains(&cp)
        || (0x0600..=0x06FF).contains(&cp)
        || (0x0750..=0x077F).contains(&cp)
        || (0x08A0..=0x08FF).contains(&cp)
        || (0xFB50..=0xFDFF).contains(&cp)
        || (0xFE70..=0xFEFF).contains(&cp)
    {
        CharDir::Rtl
    } else if ch.is_alphanumeric() {
        CharDir::Ltr
    } else {
        CharDir::Neutral
    }
}

fn reorder_line_visual(line: &str, base: LayoutDirection) -> Vec<char> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return chars;
    }

    let base_dir = match base {
        LayoutDirection::Ltr => CharDir::Ltr,
        LayoutDirection::Rtl => CharDir::Rtl,
    };

    // Segment into contiguous directional runs (neutral characters inherit base direction).
    let mut runs: Vec<(CharDir, Vec<char>)> = Vec::new();
    for ch in chars {
        let dir = match classify_bidi(ch) {
            CharDir::Neutral => base_dir,
            strong => strong,
        };
        if let Some((last_dir, buf)) = runs.last_mut()
            && *last_dir == dir
        {
            buf.push(ch);
        } else {
            runs.push((dir, vec![ch]));
        }
    }

    // Reverse characters inside RTL runs.
    for (dir, buf) in &mut runs {
        if *dir == CharDir::Rtl {
            buf.reverse();
        }
    }

    // In RTL base direction, reverse the visual order of runs across the line.
    if base == LayoutDirection::Rtl {
        runs.reverse();
    }

    runs.into_iter().flat_map(|(_, buf)| buf).collect()
}

#[cfg(test)]
mod tests {
    use alestia_util::BinaryWriter;

    use crate::atlas::FontFace;
    use crate::txf::TXF_MAGIC;

    use super::*;

    #[test]
    fn layouts_latin_greek_cjk_and_rtl_deterministically() -> Result<(), String> {
        let mut raster = FontRasterizer::new(FontFace::BuiltinFallback, 256, 256);

        let ltr = layout_text(
            &mut raster,
            "α Cen A\nHIP 71683",
            14.0,
            LayoutDirection::Ltr,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(ltr.bounds.line_count, 2);
        assert!(ltr.bounds.width > 0.0);
        assert!(ltr.bounds.height > 20.0);
        assert_eq!(ltr.glyphs[0].ch, 'α');
        assert!(ltr.glyphs[1].x > ltr.glyphs[0].x);

        // CJK wide glyph rasterizes without panic
        let cjk = layout_text(&mut raster, "星雲", 16.0, LayoutDirection::Ltr)
            .map_err(|e| e.to_string())?;
        assert_eq!(cjk.glyphs.len(), 2);
        assert!(cjk.bounds.width >= 32.0);

        // RTL Hebrew word reverses to visual order while preserving embedded digits LTR
        let rtl = layout_text(&mut raster, "שלום 42", 14.0, LayoutDirection::Rtl)
            .map_err(|e| e.to_string())?;
        let visual: String = rtl.glyphs.iter().map(|g| g.ch).collect();
        assert_eq!(visual, "42 םולש");
        assert!(raster.cached_glyph_count() > 0);
        Ok(())
    }

    #[test]
    fn loads_txf_font_and_rasterizes_glyphs() -> Result<(), String> {
        let mut w = BinaryWriter::new();
        w.write_bytes(TXF_MAGIC);
        w.write_le_u32(0x1234_5678); // little-endian
        w.write_le_u32(0); // byte format
        w.write_le_u32(8); // tex_width
        w.write_le_u32(8); // tex_height
        w.write_bytes(&8_i32.to_le_bytes()); // max_ascent
        w.write_bytes(&2_i32.to_le_bytes()); // max_descent
        w.write_le_u32(1); // 1 glyph ('A')
        w.write_le_u16(u16::from(b'A'));
        w.write_u8(4); // w
        w.write_u8(6); // h
        w.write_u8(0); // x_offset
        w.write_u8(0); // y_offset
        w.write_u8(5); // advance
        w.write_u8(0); // pad
        w.write_le_u16(0); // x
        w.write_le_u16(0); // y
        w.write_bytes(&[200_u8; 64]); // 8x8 alpha texture

        let face = FontFace::from_txf_bytes(w.as_slice()).map_err(|e| e.to_string())?;
        let mut raster = FontRasterizer::new(face, 64, 64);
        let layout = layout_text(&mut raster, "AA", 12.0, LayoutDirection::Ltr)
            .map_err(|e| e.to_string())?;
        assert_eq!(layout.glyphs.len(), 2);
        assert!((layout.bounds.width - 10.0).abs() < 1e-5);
        assert_eq!(
            raster.atlas().pixel_at(
                layout.glyphs[0].metrics.atlas_x,
                layout.glyphs[0].metrics.atlas_y
            ),
            200
        );
        Ok(())
    }
}
