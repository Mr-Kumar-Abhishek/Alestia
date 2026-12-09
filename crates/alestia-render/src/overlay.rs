//! 2D HUD text, crosshair, selection pointer, and image overlay queue (`FR-032`, `FR-037`,
//! `#2794`, `US-S9-04`).
//!
//! Converts authored sRGB UI/overlay colors strictly once when linear-HDR sRGB rendering
//! is active (`#2794`) and packs vertices for `shaders/text.wgsl` and `shaders/overlay_ui.wgsl`.

use alestia_font::TextLayout;
use glam::{Vec2, Vec4};

use crate::color_space::{MaterialColorSpace, convert_overlay_color};

/// Vertex for 2D text glyphs and HUD/image overlay quads (`32` bytes = `8 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayQuadVertex {
    /// Pixel-space screen position `(x, y)` (origin top-left).
    pub position: Vec2,
    /// Texture coordinates `(u, v)` (`[0, 1]^2` for images/glyphs).
    pub uv: Vec2,
    /// Working-space RGBA color (linear when `srgb_rendering == true`).
    pub color: Vec4,
}

impl OverlayQuadVertex {
    /// Byte stride of one packed [`OverlayQuadVertex`].
    pub const BYTE_STRIDE: usize = 32;

    /// Serialize into 32 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.uv.x,
            self.uv.y,
            self.color.x,
            self.color.y,
            self.color.z,
            self.color.w,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Overlay draw-call category separating R8 glyph atlas draws from RGBA/solid HUD draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayPassKind {
    /// Solid-color HUD geometry (`crosshair`, `selpointer`, rectangles).
    SolidUi,
    /// Textured RGBA image overlay (`celx_gl` / logo / splash).
    ImageOverlay,
    /// Single-channel R8 font glyph atlas text (`text.wgsl`).
    GlyphText,
}

/// Batched 2D overlay queue enforcing `#2794` linear/sRGB color conversion (`US-S9-04`).
#[derive(Clone, Debug)]
pub struct OverlayQueue {
    srgb_rendering: bool,
    solid_vertices: Vec<OverlayQuadVertex>,
    solid_indices: Vec<u32>,
    image_vertices: Vec<OverlayQuadVertex>,
    image_indices: Vec<u32>,
    text_vertices: Vec<OverlayQuadVertex>,
    text_indices: Vec<u32>,
}

impl OverlayQueue {
    /// Create a new 2D overlay queue configured for `srgb_rendering`.
    #[must_use]
    pub fn new(srgb_rendering: bool) -> Self {
        Self {
            srgb_rendering,
            solid_vertices: Vec::new(),
            solid_indices: Vec::new(),
            image_vertices: Vec::new(),
            image_indices: Vec::new(),
            text_vertices: Vec::new(),
            text_indices: Vec::new(),
        }
    }

    /// Return whether linear-light sRGB decoding is enabled on this queue.
    #[must_use]
    pub const fn srgb_rendering(&self) -> bool {
        self.srgb_rendering
    }

    /// Clear all queued overlay batches while retaining allocations.
    pub fn clear(&mut self) {
        self.solid_vertices.clear();
        self.solid_indices.clear();
        self.image_vertices.clear();
        self.image_indices.clear();
        self.text_vertices.clear();
        self.text_indices.clear();
    }

    /// Borrow solid UI vertices (`crosshair`, `selpointer`, boxes).
    #[must_use]
    pub fn solid_vertices(&self) -> &[OverlayQuadVertex] {
        &self.solid_vertices
    }

    /// Borrow solid UI indices.
    #[must_use]
    pub fn solid_indices(&self) -> &[u32] {
        &self.solid_indices
    }

    /// Borrow image overlay vertices.
    #[must_use]
    pub fn image_vertices(&self) -> &[OverlayQuadVertex] {
        &self.image_vertices
    }

    /// Borrow image overlay indices.
    #[must_use]
    pub fn image_indices(&self) -> &[u32] {
        &self.image_indices
    }

    /// Borrow glyph atlas text vertices (`text.wgsl`).
    #[must_use]
    pub fn text_vertices(&self) -> &[OverlayQuadVertex] {
        &self.text_vertices
    }

    /// Borrow glyph atlas text indices.
    #[must_use]
    pub fn text_indices(&self) -> &[u32] {
        &self.text_indices
    }

    /// Queue a 4-tick selection crosshair centered at `center_px` (`crosshair`).
    pub fn push_crosshair(
        &mut self,
        center_px: Vec2,
        outer_radius_px: f32,
        inner_gap_px: f32,
        thickness_px: f32,
        color: Vec4,
        source_space: MaterialColorSpace,
    ) {
        let resolved = convert_overlay_color(color, source_space, self.srgb_rendering);
        let half_t = (thickness_px * 0.5).max(0.5);
        let inner = inner_gap_px.max(0.0);
        let outer = outer_radius_px.max(inner + 1.0);

        // Left, right, top, bottom crosshair ticks.
        self.push_quad_into(
            OverlayPassKind::SolidUi,
            [
                center_px.x - outer,
                center_px.y - half_t,
                center_px.x - inner,
                center_px.y + half_t,
            ],
            [0.0, 0.0, 1.0, 1.0],
            resolved,
        );
        self.push_quad_into(
            OverlayPassKind::SolidUi,
            [
                center_px.x + inner,
                center_px.y - half_t,
                center_px.x + outer,
                center_px.y + half_t,
            ],
            [0.0, 0.0, 1.0, 1.0],
            resolved,
        );
        self.push_quad_into(
            OverlayPassKind::SolidUi,
            [
                center_px.x - half_t,
                center_px.y - outer,
                center_px.x + half_t,
                center_px.y - inner,
            ],
            [0.0, 0.0, 1.0, 1.0],
            resolved,
        );
        self.push_quad_into(
            OverlayPassKind::SolidUi,
            [
                center_px.x - half_t,
                center_px.y + inner,
                center_px.x + half_t,
                center_px.y + outer,
            ],
            [0.0, 0.0, 1.0, 1.0],
            resolved,
        );
    }

    /// Queue a directional viewport-edge selection pointer triangle (`selpointer`).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "overlay vertex counts stay far below u32::MAX"
    )]
    pub fn push_selection_pointer(
        &mut self,
        tip_px: Vec2,
        direction: Vec2,
        size_px: f32,
        color: Vec4,
        source_space: MaterialColorSpace,
    ) {
        let resolved = convert_overlay_color(color, source_space, self.srgb_rendering);
        let dir = direction.try_normalize().unwrap_or(Vec2::X);
        let perp = Vec2::new(-dir.y, dir.x);
        let base_center = tip_px - dir * size_px;
        let p0 = tip_px;
        let p1 = base_center + perp * (size_px * 0.5);
        let p2 = base_center - perp * (size_px * 0.5);

        let base_idx = self.solid_vertices.len() as u32;
        self.solid_vertices.push(OverlayQuadVertex {
            position: p0,
            uv: Vec2::new(0.5, 0.0),
            color: resolved,
        });
        self.solid_vertices.push(OverlayQuadVertex {
            position: p1,
            uv: Vec2::new(1.0, 1.0),
            color: resolved,
        });
        self.solid_vertices.push(OverlayQuadVertex {
            position: p2,
            uv: Vec2::new(0.0, 1.0),
            color: resolved,
        });
        self.solid_indices
            .extend_from_slice(&[base_idx, base_idx + 1, base_idx + 2]);
    }

    /// Queue a textured RGBA image overlay quad (`rect_px = [x0, y0, x1, y1]`).
    pub fn push_image_quad(
        &mut self,
        rect_px: [f32; 4],
        uv_rect: [f32; 4],
        tint: Vec4,
        source_space: MaterialColorSpace,
    ) {
        let resolved = convert_overlay_color(tint, source_space, self.srgb_rendering);
        self.push_quad_into(OverlayPassKind::ImageOverlay, rect_px, uv_rect, resolved);
    }

    /// Queue all glyph quads from a shaped [`TextLayout`] (`text.wgsl`).
    #[expect(
        clippy::cast_precision_loss,
        reason = "glyph bitmap dimensions are small pixel counts fitting accurately in f32"
    )]
    pub fn push_text_layout(
        &mut self,
        layout: &TextLayout,
        origin_px: Vec2,
        color: Vec4,
        source_space: MaterialColorSpace,
    ) {
        let resolved = convert_overlay_color(color, source_space, self.srgb_rendering);
        for glyph in &layout.glyphs {
            if glyph.metrics.width == 0 || glyph.metrics.height == 0 {
                continue;
            }
            let x0 = origin_px.x + glyph.x + glyph.metrics.bearing_x;
            let y0 = origin_px.y + glyph.y - glyph.metrics.bearing_y;
            let x1 = x0 + (glyph.metrics.width as f32);
            let y1 = y0 + (glyph.metrics.height as f32);
            self.push_quad_into(
                OverlayPassKind::GlyphText,
                [x0, y0, x1, y1],
                [
                    glyph.metrics.u0,
                    glyph.metrics.v0,
                    glyph.metrics.u1,
                    glyph.metrics.v1,
                ],
                resolved,
            );
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "overlay quad counts stay far below u32::MAX"
    )]
    fn push_quad_into(
        &mut self,
        kind: OverlayPassKind,
        rect: [f32; 4],
        uv: [f32; 4],
        color: Vec4,
    ) {
        let (verts, indices) = match kind {
            OverlayPassKind::SolidUi => (&mut self.solid_vertices, &mut self.solid_indices),
            OverlayPassKind::ImageOverlay => (&mut self.image_vertices, &mut self.image_indices),
            OverlayPassKind::GlyphText => (&mut self.text_vertices, &mut self.text_indices),
        };
        let base = verts.len() as u32;
        verts.push(OverlayQuadVertex {
            position: Vec2::new(rect[0], rect[1]),
            uv: Vec2::new(uv[0], uv[1]),
            color,
        });
        verts.push(OverlayQuadVertex {
            position: Vec2::new(rect[2], rect[1]),
            uv: Vec2::new(uv[2], uv[1]),
            color,
        });
        verts.push(OverlayQuadVertex {
            position: Vec2::new(rect[2], rect[3]),
            uv: Vec2::new(uv[2], uv[3]),
            color,
        });
        verts.push(OverlayQuadVertex {
            position: Vec2::new(rect[0], rect[3]),
            uv: Vec2::new(uv[0], uv[3]),
            color,
        });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Porter-Duff source-over compositing in linear-light space (`#2794`).
#[must_use]
pub fn composite_over_linear(dst: Vec4, src: Vec4) -> Vec4 {
    let a_s = src.w.clamp(0.0, 1.0);
    let a_d = dst.w.clamp(0.0, 1.0);
    let out_a = a_s + a_d * (1.0 - a_s);
    if out_a <= 1.0e-6 {
        return Vec4::ZERO;
    }
    let rgb = src.truncate() * a_s + dst.truncate() * (1.0 - a_s);
    Vec4::new(rgb.x, rgb.y, rgb.z, out_a)
}

#[cfg(test)]
mod tests {
    use alestia_font::{FontFace, FontRasterizer, layout_text};
    use alestia_util::LayoutDirection;

    use super::*;

    #[test]
    fn overlay_queue_applies_2794_gamma_correct_colors_to_crosshair_pointer_and_text()
    -> Result<(), String> {
        let mut queue = OverlayQueue::new(true);
        let authored_srgb = Vec4::new(0.8, 0.6, 0.02, 0.9);

        queue.push_crosshair(
            Vec2::new(100.0, 100.0),
            12.0,
            4.0,
            2.0,
            authored_srgb,
            MaterialColorSpace::Srgb,
        );
        queue.push_selection_pointer(
            Vec2::new(10.0, 50.0),
            Vec2::new(-1.0, 0.0),
            10.0,
            authored_srgb,
            MaterialColorSpace::Srgb,
        );
        // 4 crosshair ticks (16 verts, 24 indices) + 1 pointer triangle (3 verts, 3 indices).
        assert_eq!(queue.solid_vertices().len(), 19);
        assert_eq!(queue.solid_indices().len(), 27);
        assert!((queue.solid_vertices()[0].color.x - 0.603_827).abs() < 1.0e-4);
        assert!((queue.solid_vertices()[0].color.z - 0.001_547_99).abs() < 1.0e-5);

        // Already-linear image overlay tint is retained untouched.
        let linear_tint = Vec4::new(0.5, 0.5, 0.5, 0.5);
        queue.push_image_quad(
            [0.0, 0.0, 32.0, 32.0],
            [0.0, 0.0, 1.0, 1.0],
            linear_tint,
            MaterialColorSpace::Linear,
        );
        assert_eq!(queue.image_vertices()[0].color, linear_tint);

        // Text layout integrates cleanly with alestia-font fallback rasterizer.
        let mut rast = FontRasterizer::new(FontFace::BuiltinFallback, 256, 256);
        let layout = layout_text(&mut rast, "Sol", 14.0, LayoutDirection::Ltr)
            .map_err(|e| e.to_string())?;
        queue.push_text_layout(
            &layout,
            Vec2::new(8.0, 8.0),
            Vec4::new(1.0, 1.0, 1.0, 1.0),
            MaterialColorSpace::Srgb,
        );
        assert_eq!(queue.text_vertices().len(), 3 * 4);
        assert_eq!(queue.text_indices().len(), 3 * 6);
        assert_eq!(
            queue.text_vertices()[0].to_bytes().len(),
            OverlayQuadVertex::BYTE_STRIDE
        );
        Ok(())
    }

    #[test]
    fn linear_source_over_compositing_blends_half_alpha_linearly() {
        let black = Vec4::new(0.0, 0.0, 0.0, 1.0);
        let white_half = Vec4::new(1.0, 1.0, 1.0, 0.5);
        let out = composite_over_linear(black, white_half);
        assert!((out.x - 0.5).abs() < 1.0e-6);
        assert!((out.w - 1.0).abs() < 1.0e-6);
    }
}
