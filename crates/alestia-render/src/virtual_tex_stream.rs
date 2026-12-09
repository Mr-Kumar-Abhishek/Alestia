//! Asynchronous Virtual Texture (`.ctx`) LOD tile streamer for planetary rendering
//! (`FR-024`, `FR-034`, `NFR-004`, `US-S8-02`).
//!
//! Integrates [`alestia_image::VirtualTextureSpec`] pyramids with planetary LOD quad
//! patches: selects required `(lod, u, v)` tiles from projected screen diameter,
//! decodes missing tiles off the main thread (native) with a bounded per-frame GPU
//! upload budget (`max_uploads_per_frame`) to keep frame variance `< 4 ms`, and always
//! falls back to the finest already-resident ancestor tile so planets never blink black.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use alestia_image::{Image, MAX_RESOLUTION_LEVELS, TileCoord, VirtualTextureSpec};
use glam::Vec2;

/// Normalized UV rectangle mapped to a planetary [`TileCoord`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileUvRect {
    /// Minimum U coordinate in `[0, 1]`.
    pub u0: f32,
    /// Maximum U coordinate in `[0, 1]`.
    pub u1: f32,
    /// Minimum V coordinate in `[0, 1]`.
    pub v0: f32,
    /// Maximum V coordinate in `[0, 1]`.
    pub v1: f32,
}

/// Resolution result for a requested planetary virtual texture tile.
#[derive(Clone, Debug)]
pub struct ResolvedTile {
    /// The exact tile coordinate requested by the planetary LOD patch.
    pub requested: TileCoord,
    /// The resident tile actually bound for rendering (either `requested` or an ancestor).
    pub resident: TileCoord,
    /// Decoded image pixels for `resident`.
    pub image: Arc<Image>,
    /// Sub-UV scale/bias `(scale_u, scale_v, offset_u, offset_v)` mapping the patch's
    /// local `[0, 1]` UVs into the `resident` ancestor tile.
    pub uv_transform: [f32; 4],
    /// `true` if an exact-LOD tile was bound; `false` if a coarser ancestor fallback was used.
    pub is_exact: bool,
}

/// Streaming telemetry counters for frame-budget and cache-hit verification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamerStats {
    /// Exact-LOD resident cache hits.
    pub exact_hits: u64,
    /// Coarse ancestor fallbacks served while high-res tiles streamed in.
    pub ancestor_fallbacks: u64,
    /// Asynchronous tile swaps committed on the main thread.
    pub committed_swaps: u64,
    /// Currently queued or in-flight background tile requests.
    pub in_flight: usize,
    /// Currently resident tiles in the bounded LRU cache.
    pub resident_count: usize,
}

/// Callback used by [`VirtualTextureStreamer`] to load/decode a tile by [`TileCoord`].
pub type TileDecodeFn = Arc<dyn Fn(TileCoord) -> Option<Image> + Send + Sync>;

struct CompletedTile {
    coord: TileCoord,
    image: Option<Image>,
}

/// Non-blocking Virtual Texture tile streamer with bounded LRU cache and per-frame
/// commit budget (`US-S8-02`, `NFR-004`).
pub struct VirtualTextureStreamer {
    spec: VirtualTextureSpec,
    max_resident_tiles: usize,
    max_uploads_per_frame: usize,
    resident: BTreeMap<TileCoord, Arc<Image>>,
    lru: VecDeque<TileCoord>,
    pending: BTreeSet<TileCoord>,
    decoder: TileDecodeFn,
    stats: StreamerStats,
    #[cfg(not(target_arch = "wasm32"))]
    req_tx: std::sync::mpsc::Sender<TileCoord>,
    #[cfg(not(target_arch = "wasm32"))]
    done_rx: std::sync::mpsc::Receiver<CompletedTile>,
    #[cfg(not(target_arch = "wasm32"))]
    _worker: Option<std::thread::JoinHandle<()>>,
    #[cfg(target_arch = "wasm32")]
    done_queue: VecDeque<CompletedTile>,
}

impl std::fmt::Debug for VirtualTextureStreamer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualTextureStreamer")
            .field("spec", &self.spec)
            .field("max_resident_tiles", &self.max_resident_tiles)
            .field("max_uploads_per_frame", &self.max_uploads_per_frame)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl VirtualTextureStreamer {
    /// Create a new non-blocking streamer for `spec` with bounded LRU capacity and
    /// per-frame upload cap (`max_uploads_per_frame >= 1`).
    #[must_use]
    pub fn new(
        spec: VirtualTextureSpec,
        max_resident_tiles: usize,
        max_uploads_per_frame: usize,
        decoder: TileDecodeFn,
    ) -> Self {
        let cap = max_resident_tiles.max(4);
        let budget = max_uploads_per_frame.max(1);

        #[cfg(not(target_arch = "wasm32"))]
        {
            let (req_tx, req_rx) = std::sync::mpsc::channel::<TileCoord>();
            let (done_tx, done_rx) = std::sync::mpsc::channel::<CompletedTile>();
            let worker_decoder = Arc::clone(&decoder);
            let handle = std::thread::Builder::new()
                .name(String::from("alestia-vt-stream"))
                .spawn(move || {
                    while let Ok(coord) = req_rx.recv() {
                        let image = (worker_decoder)(coord);
                        if done_tx.send(CompletedTile { coord, image }).is_err() {
                            break;
                        }
                    }
                })
                .ok();
            Self {
                spec,
                max_resident_tiles: cap,
                max_uploads_per_frame: budget,
                resident: BTreeMap::new(),
                lru: VecDeque::new(),
                pending: BTreeSet::new(),
                decoder,
                stats: StreamerStats::default(),
                req_tx,
                done_rx,
                _worker: handle,
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            Self {
                spec,
                max_resident_tiles: cap,
                max_uploads_per_frame: budget,
                resident: BTreeMap::new(),
                lru: VecDeque::new(),
                pending: BTreeSet::new(),
                decoder,
                stats: StreamerStats::default(),
                done_queue: VecDeque::new(),
            }
        }
    }

    /// Borrow the underlying `.ctx` [`VirtualTextureSpec`].
    #[must_use]
    pub const fn spec(&self) -> &VirtualTextureSpec {
        &self.spec
    }

    /// Return current residency and swap statistics.
    #[must_use]
    pub fn stats(&self) -> StreamerStats {
        StreamerStats {
            in_flight: self.pending.len(),
            resident_count: self.resident.len(),
            ..self.stats
        }
    }

    /// Pre-insert a tile synchronously (e.g., LOD 0 base tiles during planet initialization).
    pub fn seed_tile(&mut self, coord: TileCoord, image: Image) {
        self.insert_resident(coord, Arc::new(image));
    }

    /// Select the target Virtual Texture LOD (`0..=12`) for a planet with projected
    /// screen diameter `screen_diameter_px`.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "clamped log2 LOD index fits cleanly in u8"
    )]
    pub fn target_lod_for_screen_diameter(&self, screen_diameter_px: f32) -> u8 {
        let base_h = (self.spec.base_pixel_height().max(1)) as f32;
        if !screen_diameter_px.is_finite() || screen_diameter_px <= base_h {
            return 0;
        }
        let lod = (screen_diameter_px / base_h).log2().ceil().max(0.0) as u32;
        lod.min(MAX_RESOLUTION_LEVELS - 1) as u8
    }

    /// Compute the normalized UV rectangle `[u0, u1] x [v0, v1]` covered by `coord`.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "tile grid coordinates convert accurately to f32 UV bounds"
    )]
    pub fn tile_uv_rect(&self, coord: TileCoord) -> Option<TileUvRect> {
        let max_u = self.spec.tiles_u(coord.lod)?;
        let max_v = self.spec.tiles_v(coord.lod)?;
        if coord.u >= max_u || coord.v >= max_v {
            return None;
        }
        let du = 1.0 / (max_u as f32);
        let dv = 1.0 / (max_v as f32);
        Some(TileUvRect {
            u0: (coord.u as f32) * du,
            u1: ((coord.u + 1) as f32) * du,
            v0: (coord.v as f32) * dv,
            v1: ((coord.v + 1) as f32) * dv,
        })
    }

    /// Enumerate all tiles at `lod` intersecting normalized UV bounds `min_uv..=max_uv`.
    #[must_use]
    pub fn select_visible_tiles(&self, lod: u8, min_uv: Vec2, max_uv: Vec2) -> Vec<TileCoord> {
        let Some(c_min) = self
            .spec
            .coord_from_uv(lod, f64::from(min_uv.x), f64::from(min_uv.y))
        else {
            return Vec::new();
        };
        let Some(c_max) = self
            .spec
            .coord_from_uv(lod, f64::from(max_uv.x), f64::from(max_uv.y))
        else {
            return Vec::new();
        };

        let u_start = c_min.u.min(c_max.u);
        let u_end = c_min.u.max(c_max.u);
        let v_start = c_min.v.min(c_max.v);
        let v_end = c_min.v.max(c_max.v);

        let mut coords = Vec::new();
        for v in v_start..=v_end {
            for u in u_start..=u_end {
                coords.push(TileCoord { lod, u, v });
            }
        }
        coords
    }

    /// Drain up to `max_uploads_per_frame` completed background tiles into the resident cache
    /// without blocking the render thread (`NFR-004`). Returns the number of committed swaps.
    pub fn poll_completed_swaps(&mut self) -> usize {
        let mut committed = 0_usize;
        while committed < self.max_uploads_per_frame {
            #[cfg(not(target_arch = "wasm32"))]
            let next = self.done_rx.try_recv().ok();
            #[cfg(target_arch = "wasm32")]
            let next = self.done_queue.pop_front();

            let Some(item) = next else {
                break;
            };
            self.pending.remove(&item.coord);
            if let Some(image) = item.image {
                self.insert_resident(item.coord, Arc::new(image));
                self.stats.committed_swaps += 1;
                committed += 1;
            }
        }
        committed
    }

    /// Request `coord` non-blockingly and immediately return either the exact resident tile
    /// or the finest already-resident ancestor tile with its UV sub-rectangle transform.
    pub fn request_tile(&mut self, coord: TileCoord) -> Option<ResolvedTile> {
        if let Some(img) = self.resident.get(&coord).cloned() {
            self.touch_lru(coord);
            self.stats.exact_hits += 1;
            return Some(ResolvedTile {
                requested: coord,
                resident: coord,
                image: img,
                uv_transform: [1.0, 1.0, 0.0, 0.0],
                is_exact: true,
            });
        }

        self.enqueue_async(coord);

        // Walk up the pyramid to the finest resident ancestor tile so rendering never stalls.
        let mut cur = coord;
        let mut levels_up = 0_u32;
        while cur.lod > 0 {
            cur = TileCoord {
                lod: cur.lod - 1,
                u: cur.u >> 1,
                v: cur.v >> 1,
            };
            levels_up += 1;
            if let Some(img) = self.resident.get(&cur).cloned() {
                self.touch_lru(cur);
                self.stats.ancestor_fallbacks += 1;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "LOD tile divisor and local tile offsets are small powers of two"
                )]
                let (divisor, local_u, local_v) = (
                    (1_u32 << levels_up) as f32,
                    (coord.u & ((1_u32 << levels_up) - 1)) as f32,
                    (coord.v & ((1_u32 << levels_up) - 1)) as f32,
                );
                let scale = 1.0 / divisor;
                return Some(ResolvedTile {
                    requested: coord,
                    resident: cur,
                    image: img,
                    uv_transform: [scale, scale, local_u * scale, local_v * scale],
                    is_exact: false,
                });
            }
        }

        None
    }

    fn enqueue_async(&mut self, coord: TileCoord) {
        if self.spec.tile_path(coord).is_none() || !self.pending.insert(coord) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.req_tx.send(coord).is_err() {
                // Worker exited or failed to spawn; decode inline as safe fallback.
                let image = (self.decoder)(coord);
                self.pending.remove(&coord);
                if let Some(img) = image {
                    self.insert_resident(coord, Arc::new(img));
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let image = (self.decoder)(coord);
            self.done_queue.push_back(CompletedTile { coord, image });
        }
    }

    fn insert_resident(&mut self, coord: TileCoord, image: Arc<Image>) {
        if let Some(slot) = self.resident.get_mut(&coord) {
            *slot = image;
            self.touch_lru(coord);
            return;
        }
        while self.resident.len() >= self.max_resident_tiles {
            if let Some(evict) = self.lru.pop_front() {
                self.resident.remove(&evict);
            } else {
                break;
            }
        }
        self.resident.insert(coord, image);
        self.lru.push_back(coord);
    }

    fn touch_lru(&mut self, coord: TileCoord) {
        if let Some(pos) = self.lru.iter().position(|c| *c == coord) {
            self.lru.remove(pos);
        }
        self.lru.push_back(coord);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use alestia_image::{ColorSpace, PixelFormat};

    use super::*;

    fn make_tile_image(r: u8, g: u8, b: u8) -> Option<Image> {
        let mut data = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            data.extend_from_slice(&[r, g, b, 255]);
        }
        Image::new(4, 4, 1, PixelFormat::Rgba8, ColorSpace::Srgb, data).ok()
    }

    fn sample_spec() -> VirtualTextureSpec {
        VirtualTextureSpec {
            image_directory: PathBuf::from("earth_vt"),
            base_split: 0,
            tile_size: 256,
            tile_prefix: String::from("tx_"),
            tile_type: String::from("dds"),
            color_space: ColorSpace::Srgb,
        }
    }

    #[test]
    fn async_tile_streamer_serves_ancestor_fallback_then_swaps_in_high_res_tile()
    -> Result<(), String> {
        let spec = sample_spec();
        let decoder: TileDecodeFn = Arc::new(|coord| {
            let level = coord.lod.saturating_mul(40);
            make_tile_image(level, 128, 255)
        });

        let mut streamer = VirtualTextureStreamer::new(spec, 8, 2, decoder);
        let lod0 = TileCoord { lod: 0, u: 0, v: 0 };
        let base_img = make_tile_image(10, 20, 30).ok_or("base tile image")?;
        streamer.seed_tile(lod0, base_img);

        // Request an LOD 2 descendant before it has streamed in.
        let lod2 = TileCoord { lod: 2, u: 3, v: 1 };
        let initial = streamer.request_tile(lod2);
        assert!(initial.is_some());
        if let Some(resolved) = initial {
            assert!(!resolved.is_exact);
            assert_eq!(resolved.resident, lod0);
            // 2 levels up => 1/4 scale, offset (3/4, 1/4).
            assert_eq!(resolved.uv_transform, [0.25, 0.25, 0.75, 0.25]);
        }

        // Wait briefly for the background worker to finish decoding, then commit on main thread.
        let deadline = Instant::now() + Duration::from_secs(2);
        while streamer.poll_completed_swaps() == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }

        let swapped = streamer.request_tile(lod2);
        assert!(swapped.is_some());
        if let Some(resolved) = swapped {
            assert!(resolved.is_exact);
            assert_eq!(resolved.resident, lod2);
            assert_eq!(resolved.uv_transform, [1.0, 1.0, 0.0, 0.0]);
        }
        assert!(streamer.stats().committed_swaps >= 1);
        assert!(streamer.stats().ancestor_fallbacks >= 1);
        assert!(streamer.stats().exact_hits >= 1);
        Ok(())
    }

    #[test]
    fn target_lod_and_visible_tile_selection_cover_uv_bounds() {
        let spec = sample_spec();
        let decoder: TileDecodeFn = Arc::new(|_| None);
        let streamer = VirtualTextureStreamer::new(spec, 8, 4, decoder);

        assert_eq!(streamer.target_lod_for_screen_diameter(100.0), 0);
        assert_eq!(streamer.target_lod_for_screen_diameter(1024.0), 2);
        let tiles = streamer.select_visible_tiles(1, Vec2::new(0.0, 0.0), Vec2::new(0.49, 0.49));
        assert_eq!(tiles.len(), 2); // u in {0, 1}, v in {0}
        let rect = streamer.tile_uv_rect(TileCoord { lod: 1, u: 1, v: 0 });
        assert_eq!(
            rect,
            Some(TileUvRect {
                u0: 0.25,
                u1: 0.5,
                v0: 0.0,
                v1: 0.5
            })
        );
    }
}
