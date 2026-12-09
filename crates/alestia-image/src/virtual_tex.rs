//! Virtual Texture (`.ctx`) pyramid resolver and bounded non-blocking tile cache (`FR-024`, `FR-030`).
//!
//! Matches Celestia's `src/celengine/virtualtex.cpp` and `test/unit/loader_validation_test.cpp`.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alestia_util::{Parser, TokenType, Value};

use crate::pixel::{ColorSpace, Image, ImageError};

/// Maximum number of virtual texture resolution levels (`LOD 0..=12`).
pub const MAX_RESOLUTION_LEVELS: u32 = 13;
/// Maximum allowed `BaseSplit` matching Celestia (`31 - MAX_RESOLUTION_LEVELS - 1 = 17`).
pub const MAX_BASE_SPLIT: u32 = 31 - MAX_RESOLUTION_LEVELS - 1;
/// Minimum permitted tile width/height in pixels.
pub const MIN_TILE_SIZE: u32 = 64;

/// Discrete tile coordinate inside a virtual texture pyramid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileCoord {
    /// Level of detail (`0..=12`).
    pub lod: u8,
    /// Horizontal tile index (`0..tiles_u(lod)`).
    pub u: u32,
    /// Vertical tile index (`0..tiles_v(lod)`).
    pub v: u32,
}

/// Parsed `.ctx` Virtual Texture descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualTextureSpec {
    /// Root directory containing `level0/`, `level1/`, ... subdirectories.
    pub image_directory: PathBuf,
    /// Log2 of the vertical tile count at LOD 0 (`0..=17`).
    pub base_split: u32,
    /// Power-of-two square tile dimension in pixels (`>= 64`).
    pub tile_size: u32,
    /// Filename prefix before `{u}_{v}.{tile_type}` (default `"tx_"`).
    pub tile_prefix: String,
    /// File extension without leading dot (default `"dds"`).
    pub tile_type: String,
    /// Color space applied to loaded tiles.
    pub color_space: ColorSpace,
}

impl VirtualTextureSpec {
    /// Number of horizontal tiles at `lod` (`2^(lod + base_split + 1)`).
    #[must_use]
    pub fn tiles_u(&self, lod: u8) -> Option<u32> {
        let shift = u32::from(lod)
            .checked_add(self.base_split)?
            .checked_add(1)?;
        (u32::from(lod) < MAX_RESOLUTION_LEVELS && shift < 32).then(|| 1_u32 << shift)
    }

    /// Number of vertical tiles at `lod` (`2^(lod + base_split)`).
    #[must_use]
    pub fn tiles_v(&self, lod: u8) -> Option<u32> {
        let shift = u32::from(lod).checked_add(self.base_split)?;
        (u32::from(lod) < MAX_RESOLUTION_LEVELS && shift < 32).then(|| 1_u32 << shift)
    }

    /// Base-LOD total pixel width (`tile_size << (base_split + 1)`).
    #[must_use]
    pub const fn base_pixel_width(&self) -> u32 {
        self.tile_size << (self.base_split + 1)
    }

    /// Base-LOD total pixel height (`tile_size << base_split`).
    #[must_use]
    pub const fn base_pixel_height(&self) -> u32 {
        self.tile_size << self.base_split
    }

    /// Resolve the relative asset path for `coord`: `<image_directory>/level{lod}/{prefix}{u}_{v}.{ext}`.
    ///
    /// Returns `None` if `coord` is outside the valid LOD or tile grid bounds.
    #[must_use]
    pub fn tile_path(&self, coord: TileCoord) -> Option<PathBuf> {
        let max_u = self.tiles_u(coord.lod)?;
        let max_v = self.tiles_v(coord.lod)?;
        if coord.u >= max_u || coord.v >= max_v {
            return None;
        }
        let level_dir = format!("level{}", coord.lod);
        let filename = format!(
            "{}{}_{}.{}",
            self.tile_prefix, coord.u, coord.v, self.tile_type
        );
        Some(self.image_directory.join(level_dir).join(filename))
    }

    /// Map normalized UV coordinates (`[0, 1] x [0, 1]`) at `lod` to a [`TileCoord`].
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped normalized UV scaled by bounded tile grid count fits in u32"
    )]
    pub fn coord_from_uv(&self, lod: u8, u_norm: f64, v_norm: f64) -> Option<TileCoord> {
        let max_u = self.tiles_u(lod)?;
        let max_v = self.tiles_v(lod)?;
        let u = (u_norm.clamp(0.0, 1.0) * f64::from(max_u)).floor() as u32;
        let v = (v_norm.clamp(0.0, 1.0) * f64::from(max_v)).floor() as u32;
        Some(TileCoord {
            lod,
            u: u.min(max_u - 1),
            v: v.min(max_v - 1),
        })
    }
}

/// Parse a `.ctx` Virtual Texture declaration (`VirtualTexture { ... }`).
///
/// Enforces Celestia's `BaseSplit` and `TileSize` overflow guards (`loader_validation_test.cpp`).
///
/// # Errors
/// Returns [`ImageError`] if syntax is invalid or `BaseSplit`/`TileSize` violate safe bounds.
pub fn parse_virtual_texture_ctx(
    input: &str,
    base_dir: &Path,
    color_space: ColorSpace,
) -> Result<VirtualTextureSpec, ImageError> {
    let mut parser = Parser::from_str(input);
    let tok = parser.tokenizer_mut().next_token();
    if tok != TokenType::Name || parser.tokenizer().name_value() != Some("VirtualTexture") {
        return Err(ImageError::InvalidFormat(String::from(
            "expected 'VirtualTexture' header in .ctx file",
        )));
    }

    let val = parser
        .read_value()
        .map_err(|err| ImageError::InvalidFormat(err.to_string()))?;
    let Value::Hash(params) = val else {
        return Err(ImageError::InvalidFormat(String::from(
            "expected '{ ... }' block after VirtualTexture",
        )));
    };

    let raw_dir = params.get_string("ImageDirectory").ok_or_else(|| {
        ImageError::InvalidFormat(String::from("ImageDirectory missing in virtual texture"))
    })?;

    let base_split_f = params.get_number("BaseSplit").ok_or_else(|| {
        ImageError::InvalidFormat(String::from("BaseSplit missing in virtual texture"))
    })?;
    if !base_split_f.is_finite()
        || base_split_f < 0.0
        || base_split_f > f64::from(MAX_BASE_SPLIT)
        || base_split_f.fract() != 0.0
    {
        return Err(ImageError::ResourceLimitExceeded(format!(
            "invalid VirtualTexture BaseSplit {base_split_f} (must be integer 0..={MAX_BASE_SPLIT})"
        )));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated finite integer in 0..=17"
    )]
    let base_split = base_split_f as u32;

    let tile_size_f = params.get_number("TileSize").ok_or_else(|| {
        ImageError::InvalidFormat(String::from("TileSize missing in virtual texture"))
    })?;
    let max_tile_size = (i32::MAX as u32) >> (base_split + 1);
    if !tile_size_f.is_finite()
        || tile_size_f < f64::from(MIN_TILE_SIZE)
        || tile_size_f > f64::from(max_tile_size)
        || tile_size_f.fract() != 0.0
    {
        return Err(ImageError::ResourceLimitExceeded(format!(
            "invalid VirtualTexture TileSize {tile_size_f} (max {max_tile_size})"
        )));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "validated finite integer in 64..=max_tile_size"
    )]
    let tile_size = tile_size_f as u32;
    if !tile_size.is_power_of_two() {
        return Err(ImageError::InvalidFormat(format!(
            "VirtualTexture TileSize {tile_size} must be a power of two"
        )));
    }

    let tile_prefix = params.get_string("TilePrefix").unwrap_or("tx_").to_owned();
    let tile_type = params.get_string("TileType").unwrap_or("dds").to_owned();

    let dir_path = PathBuf::from(raw_dir);
    let image_directory = if dir_path.is_relative() {
        base_dir.join(dir_path)
    } else {
        dir_path
    };

    Ok(VirtualTextureSpec {
        image_directory,
        base_split,
        tile_size,
        tile_prefix,
        tile_type,
        color_space,
    })
}

/// Lifecycle state of an asynchronous virtual-texture tile request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TileState {
    /// Tile has been queued for background I/O/decoding.
    Pending,
    /// Tile is decoded and ready for GPU upload.
    Ready(Arc<Image>),
    /// Tile failed to load (e.g. missing file at this LOD — fall back to parent LOD).
    Failed(String),
}

/// Bounded non-blocking cache for virtual-texture tiles with LRU eviction.
#[derive(Clone, Debug)]
pub struct VirtualTextureCache {
    max_entries: usize,
    entries: BTreeMap<TileCoord, TileState>,
    lru_order: VecDeque<TileCoord>,
    pending_queue: VecDeque<TileCoord>,
}

impl VirtualTextureCache {
    /// Create a cache retaining at most `max_entries` resident tiles (minimum `1`).
    #[must_use]
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            entries: BTreeMap::new(),
            lru_order: VecDeque::new(),
            pending_queue: VecDeque::new(),
        }
    }

    /// Number of tracked tile entries (ready, pending, or failed).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return `true` when the cache has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Non-blocking lookup: returns the current [`TileState`], or queues `coord` as `Pending`.
    pub fn request_tile(&mut self, coord: TileCoord) -> &TileState {
        if self.entries.contains_key(&coord) {
            self.touch_lru(coord);
        } else {
            self.evict_if_full();
            self.entries.insert(coord, TileState::Pending);
            self.lru_order.push_back(coord);
            self.pending_queue.push_back(coord);
        }
        // Always present because we inserted above if missing.
        &self.entries[&coord]
    }

    /// Pop the next queued [`TileCoord`] for a background loader worker.
    pub fn pop_pending(&mut self) -> Option<TileCoord> {
        self.pending_queue.pop_front()
    }

    /// Complete a background tile load with a decoded [`Image`].
    pub fn complete_tile(&mut self, coord: TileCoord, image: Arc<Image>) {
        if !self.entries.contains_key(&coord) {
            self.evict_if_full();
            self.lru_order.push_back(coord);
        } else {
            self.touch_lru(coord);
        }
        self.entries.insert(coord, TileState::Ready(image));
    }

    /// Record a background load failure so the renderer can fall back to a coarser LOD.
    pub fn fail_tile(&mut self, coord: TileCoord, reason: impl Into<String>) {
        if !self.entries.contains_key(&coord) {
            self.evict_if_full();
            self.lru_order.push_back(coord);
        }
        self.entries.insert(coord, TileState::Failed(reason.into()));
    }

    /// Look up the best currently resident tile for `coord`, walking up to coarser parent LODs.
    #[must_use]
    pub fn best_ready_tile(&self, mut coord: TileCoord) -> Option<(TileCoord, &Arc<Image>)> {
        loop {
            if let Some(TileState::Ready(img)) = self.entries.get(&coord) {
                return Some((coord, img));
            }
            if coord.lod == 0 {
                return None;
            }
            coord = TileCoord {
                lod: coord.lod - 1,
                u: coord.u / 2,
                v: coord.v / 2,
            };
        }
    }

    fn touch_lru(&mut self, coord: TileCoord) {
        if let Some(pos) = self.lru_order.iter().position(|&c| c == coord) {
            self.lru_order.remove(pos);
        }
        self.lru_order.push_back(coord);
    }

    fn evict_if_full(&mut self) {
        while self.entries.len() >= self.max_entries {
            if let Some(oldest) = self.lru_order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::pixel::PixelFormat;

    use super::*;

    #[test]
    fn rejects_unsafe_virtual_texture_dimensions_upstream_validation() {
        let invalid = r#"VirtualTexture { ImageDirectory "." BaseSplit 18 TileSize 64 }"#;
        assert!(matches!(
            parse_virtual_texture_ctx(invalid, Path::new("textures"), ColorSpace::Srgb),
            Err(ImageError::ResourceLimitExceeded(_))
        ));

        let non_pow2 = r#"VirtualTexture { ImageDirectory "." BaseSplit 0 TileSize 100 }"#;
        assert!(
            parse_virtual_texture_ctx(non_pow2, Path::new("textures"), ColorSpace::Srgb).is_err()
        );
    }

    #[test]
    fn resolves_lod_tiles_and_caches_with_parent_fallback() -> Result<(), String> {
        let ctx = r#"
        VirtualTexture
        {
            ImageDirectory "earth_vt"
            BaseSplit 0
            TileSize 512
            TilePrefix "tx_"
            TileType "png"
        }
        "#;
        let spec = parse_virtual_texture_ctx(ctx, Path::new("hires"), ColorSpace::Srgb)
            .map_err(|e| e.to_string())?;
        assert_eq!(spec.base_pixel_width(), 1024);
        assert_eq!(spec.base_pixel_height(), 512);
        assert_eq!(spec.tiles_u(0), Some(2));
        assert_eq!(spec.tiles_v(0), Some(1));
        assert_eq!(spec.tiles_u(12), Some(8192));
        assert_eq!(spec.tiles_u(13), None);

        let coord = spec.coord_from_uv(2, 0.75, 0.5).ok_or("coord")?;
        let path = spec.tile_path(coord).ok_or("path")?;
        assert_eq!(path, PathBuf::from("hires/earth_vt/level2/tx_6_2.png"));

        let mut cache = VirtualTextureCache::new(2);
        let parent = TileCoord { lod: 0, u: 1, v: 0 };
        let child = TileCoord { lod: 1, u: 3, v: 1 };
        assert_eq!(*cache.request_tile(parent), TileState::Pending);
        assert_eq!(cache.pop_pending(), Some(parent));

        let tile_img = Arc::new(
            Image::new(
                1,
                1,
                1,
                PixelFormat::Rgba8,
                ColorSpace::Srgb,
                vec![1, 2, 3, 255],
            )
            .map_err(|e| e.to_string())?,
        );
        cache.complete_tile(parent, tile_img);

        // Requesting uncached child falls back cleanly to resident parent LOD
        assert_eq!(*cache.request_tile(child), TileState::Pending);
        let (fallback_coord, _) = cache.best_ready_tile(child).ok_or("missing fallback")?;
        assert_eq!(fallback_coord, parent);

        // Eviction caps size at max_entries=2
        let extra = TileCoord { lod: 0, u: 0, v: 0 };
        cache.fail_tile(extra, "404");
        assert_eq!(cache.len(), 2);
        Ok(())
    }
}
