//! Dynamic scene depth partitioning with planetary ring far-clipping safety (`FR-029`, `#2785`, `#2786`).
//!
//! Matches Celestia's `src/celengine/depthpartition.cpp` and `test/unit/depthpartition_test.cpp`.

/// Renderable category used to order entries and identify spanning planetary rings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderableType {
    /// Solid or gas planetary body / moon / mesh.
    Body,
    /// Point or resolved star.
    Star,
    /// Atmospheric scattering shell.
    Atmosphere,
    /// Combined planetary ring system.
    RingSystem,
    /// Front (near-side) ring half-plane.
    RingSystemNear,
    /// Back (far-side) ring half-plane.
    RingSystemFar,
    /// Comet tail or diffuse volume.
    CometTail,
}

impl RenderableType {
    /// Return `true` for planetary ring renderables that span across body/moon intervals.
    #[must_use]
    pub const fn is_ring(self) -> bool {
        matches!(
            self,
            Self::RingSystem | Self::RingSystemNear | Self::RingSystemFar
        )
    }

    /// Back-to-front compositing priority within a shared depth partition (smaller draws first).
    #[must_use]
    pub const fn compositing_priority(self) -> u8 {
        match self {
            Self::RingSystemFar => 0,
            Self::Atmosphere => 1,
            Self::RingSystemNear | Self::RingSystem => 2,
            Self::Body | Self::Star | Self::CometTail => 3,
        }
    }
}

/// View-space depth extent of one renderable in Celestia's negative-Z camera convention
/// (`far_z <= near_z < 0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderListEntry {
    /// Renderable category.
    pub renderable_type: RenderableType,
    /// Nearest view-space Z (negative, closest to 0).
    pub near_z: f32,
    /// Farthest view-space Z (most negative).
    pub far_z: f32,
    /// Projected disc size in pixels (entries `< 1.0` do not create dedicated intervals).
    pub disc_size_in_pixels: f32,
}

impl RenderListEntry {
    /// Construct a [`RenderListEntry`] from positive camera distances `near_distance <= far_distance`.
    #[must_use]
    pub const fn from_distances(
        renderable_type: RenderableType,
        near_distance: f32,
        far_distance: f32,
        disc_size_in_pixels: f32,
    ) -> Self {
        Self {
            renderable_type,
            near_z: -near_distance,
            far_z: -far_distance,
            disc_size_in_pixels,
        }
    }
}

/// A single frustum depth buffer slice (`far_z < near_z < 0`), ordered back-to-front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthBufferPartition {
    /// Near plane view-space Z (negative, closer to camera).
    pub near_z: f32,
    /// Far plane view-space Z (more negative, farther from camera).
    pub far_z: f32,
}

/// Simplified positive-distance extent matching Walkthrough 3 of the Alestia TDD Guide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthExtent {
    /// Positive near distance from observer.
    pub near: f64,
    /// Positive far distance from observer.
    pub far: f64,
    /// `true` if this extent belongs to a planetary ring.
    pub is_ring: bool,
}

/// Positive-distance interval returned by [`partition_depth_intervals`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthInterval {
    /// Positive near plane distance.
    pub near: f64,
    /// Positive far plane distance.
    pub far: f64,
}

const DEFAULT_NEAR_Z: f32 = -1.0;
const DEFAULT_FAR_Z: f32 = -1.0e6;
const RING_FAR_MARGIN: f32 = 1.05;

/// Partition a set of positive-distance [`DepthExtent`]s into contiguous depth intervals
/// without clipping planetary ring far planes (`#2785`, `#2786`).
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "converts walkthrough f64 extents to f32 view-space depth partitions"
)]
pub fn partition_depth_intervals(extents: &[DepthExtent]) -> Vec<DepthInterval> {
    let entries: Vec<RenderListEntry> = extents
        .iter()
        .map(|ext| {
            let kind = if ext.is_ring {
                RenderableType::RingSystem
            } else {
                RenderableType::Body
            };
            RenderListEntry::from_distances(kind, ext.near as f32, ext.far as f32, 100.0)
        })
        .collect();

    build_depth_partitions(&entries, None, None)
        .into_iter()
        .map(|p| DepthInterval {
            near: f64::from(-p.near_z),
            far: f64::from(-p.far_z),
        })
        .collect()
}

/// Build contiguous back-to-front [`DepthBufferPartition`] slices covering `entries`
/// and optional external clip bounds `min_near_z` / `max_far_z` (negative view-space Z).
///
/// Key invariants (matching upstream `depthpartition_test.cpp`):
/// - Non-ring resolved objects (`disc_size_in_pixels >= 1.0`) form merged opaque intervals,
///   interleaved with gap partitions so spanning rings and subpixel stars render without Z-fighting.
/// - Adjacent partitions share exact boundary planes: `partitions[i].far_z == partitions[i-1].near_z`.
/// - Ring-only scenes extend `far_z` beyond the ring far extent so rings are never far-clipped (`#2786`).
#[must_use]
pub fn build_depth_partitions(
    entries: &[RenderListEntry],
    min_near_z: Option<f32>,
    max_far_z: Option<f32>,
) -> Vec<DepthBufferPartition> {
    // 1. Collect opaque depth-defining intervals (non-ring, >= 1px disc).
    let mut intervals: Vec<(f32, f32)> = entries
        .iter()
        .filter(|e| !e.renderable_type.is_ring() && e.disc_size_in_pixels >= 1.0)
        .map(|e| (e.far_z.min(e.near_z), e.near_z.max(e.far_z)))
        .collect();

    // Sort back-to-front (most negative far_z first).
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Merge overlapping opaque intervals.
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (far_z, near_z) in intervals {
        if let Some(last) = merged.last_mut()
            && far_z <= last.1
        {
            last.1 = last.1.max(near_z);
        } else {
            merged.push((far_z, near_z));
        }
    }

    // Determine global outer far/near bounds across all entries + external clip bounds.
    let mut global_far = entries
        .iter()
        .map(|e| e.far_z.min(e.near_z))
        .reduce(f32::min);
    let mut global_near = entries
        .iter()
        .map(|e| e.near_z.max(e.far_z))
        .reduce(f32::max);

    let has_rings = entries.iter().any(|e| e.renderable_type.is_ring());
    if has_rings && let Some(gf) = global_far {
        global_far = Some(gf * RING_FAR_MARGIN);
    }

    if let Some(ext_far) = max_far_z {
        global_far = Some(global_far.map_or(ext_far, |g| g.min(ext_far)));
    }
    if let Some(ext_near) = min_near_z {
        global_near = Some(global_near.map_or(ext_near, |g| g.max(ext_near)));
    }

    if merged.is_empty() {
        let near_z = global_near.unwrap_or(DEFAULT_NEAR_Z);
        let far_z = global_far
            .map(|f| if f < near_z { f } else { near_z * 2.0 })
            .unwrap_or(DEFAULT_FAR_Z);
        return vec![DepthBufferPartition { near_z, far_z }];
    }

    // Build alternating back-to-front partitions:
    // [far_gap?] -> opaque[0] -> gap(0..1) -> opaque[1] -> ... -> [near_gap?]
    let mut partitions = Vec::new();
    let farthest = global_far.map_or(merged[0].0, |gf| gf.min(merged[0].0));
    if farthest < merged[0].0 {
        partitions.push(DepthBufferPartition {
            far_z: farthest,
            near_z: merged[0].0,
        });
    } else if has_rings {
        // Reserve back gap for spanning rings when ring extends beyond farthest body
        partitions.push(DepthBufferPartition {
            far_z: merged[0].0 * RING_FAR_MARGIN,
            near_z: merged[0].0,
        });
    }

    for (idx, &(far_z, near_z)) in merged.iter().enumerate() {
        partitions.push(DepthBufferPartition { near_z, far_z });
        if let Some(&(next_far, _)) = merged.get(idx + 1) {
            partitions.push(DepthBufferPartition {
                far_z: near_z,
                near_z: next_far,
            });
        }
    }

    let last_near = merged.last().map_or(DEFAULT_NEAR_Z, |m| m.1);
    let nearest = global_near.map_or(last_near, |gn| gn.max(last_near));
    if nearest > last_near {
        partitions.push(DepthBufferPartition {
            far_z: last_near,
            near_z: nearest,
        });
    } else if has_rings {
        partitions.push(DepthBufferPartition {
            far_z: last_near,
            near_z: (last_near * 0.5).min(-1e-6),
        });
    }

    partitions
}

/// Assign each [`RenderListEntry`] (by index into `entries`) to every overlapping
/// [`DepthBufferPartition`], sorted in back-to-front compositing order within each partition.
#[must_use]
pub fn partition_render_list(
    entries: &[RenderListEntry],
    partitions: &[DepthBufferPartition],
) -> Vec<Vec<usize>> {
    let mut groups = vec![Vec::new(); partitions.len()];

    for (entry_idx, entry) in entries.iter().enumerate() {
        let e_far = entry.far_z.min(entry.near_z);
        let e_near = entry.near_z.max(entry.far_z);

        if entry.renderable_type.is_ring() {
            // Spanning rings are drawn in every partition overlapping their depth range.
            for (p_idx, part) in partitions.iter().enumerate() {
                if e_far < part.near_z && e_near > part.far_z {
                    groups[p_idx].push(entry_idx);
                }
            }
        } else if entry.disc_size_in_pixels < 1.0 {
            // Subpixel points belong to the single tightest interval containing `near_z`.
            let z = entry.near_z;
            if let Some(p_idx) = partitions
                .iter()
                .rposition(|p| z >= p.far_z && z <= p.near_z)
            {
                groups[p_idx].push(entry_idx);
            }
        } else {
            for (p_idx, part) in partitions.iter().enumerate() {
                if e_far < part.near_z && e_near > part.far_z {
                    groups[p_idx].push(entry_idx);
                }
            }
        }
    }

    for group in &mut groups {
        group.sort_by_key(|&idx| {
            let ty = entries[idx].renderable_type;
            (ty.compositing_priority(), idx)
        });
    }

    groups
}

#[cfg(test)]
mod tests {
    use alestia_math::{DVec4, perspective};

    use super::*;

    fn make_entry(ty: RenderableType, near: f32, far: f32) -> RenderListEntry {
        RenderListEntry::from_distances(ty, near, far, 100.0)
    }

    #[test]
    fn rings_span_independent_moon_and_planet_intervals_in_compositing_order() {
        let entries = [
            make_entry(RenderableType::Body, 0.0587, 219.7),
            make_entry(RenderableType::Body, 45_000.0, 200_000.0),
            make_entry(RenderableType::RingSystemNear, 70.0, 252_000.0),
            make_entry(RenderableType::Atmosphere, 41_743.0, 198_682.0),
            make_entry(RenderableType::RingSystemFar, 70.0, 252_000.0),
        ];

        let partitions = build_depth_partitions(&entries, None, None);
        let groups = partition_render_list(&entries, &partitions);
        assert_eq!(partitions.len(), 5);
        for i in 1..partitions.len() {
            assert_eq!(
                partitions[i].far_z.to_bits(),
                partitions[i - 1].near_z.to_bits()
            );
        }

        // Planet interval (index 1) has exact Atmosphere near & Planet far
        assert_eq!(partitions[1].near_z.to_bits(), entries[3].near_z.to_bits());
        assert_eq!(partitions[1].far_z.to_bits(), entries[1].far_z.to_bits());
        // Moon interval (index 3) has exact Moon bounds
        assert_eq!(partitions[3].near_z.to_bits(), entries[0].near_z.to_bits());
        assert_eq!(partitions[3].far_z.to_bits(), entries[0].far_z.to_bits());

        // Compositing order: RingFar (4), Atmosphere (3), RingNear (2), Body (1)
        assert_eq!(groups[1], vec![4, 3, 2, 1]);
        // Moon interval: RingFar (4), RingNear (2), Moon Body (0)
        assert_eq!(groups[3], vec![4, 2, 0]);
        // Foreground gap (4) empty because rings stop at 70 while moon is at 0.0587
        assert!(groups[4].is_empty());
        // Far gap (0) and mid gap (2) contain rings only in far->near order
        assert_eq!(groups[0], vec![4, 2]);
        assert_eq!(groups[2], vec![4, 2]);
    }

    #[test]
    fn subpixel_entries_use_gaps_without_merging_intervals() {
        let mut entries = [
            make_entry(RenderableType::Body, 1.0, 100.0),
            make_entry(RenderableType::Star, 1000.0, 1000.0),
            make_entry(RenderableType::Body, 10_000.0, 20_000.0),
        ];
        entries[1].disc_size_in_pixels = 0.5;

        let partitions = build_depth_partitions(&entries, None, None);
        let groups = partition_render_list(&entries, &partitions);
        assert_eq!(partitions.len(), 3);
        assert_eq!(groups[1], vec![1]);
        assert_eq!(partitions[1].far_z.to_bits(), entries[2].near_z.to_bits());
        assert_eq!(partitions[1].near_z.to_bits(), entries[0].far_z.to_bits());
    }

    #[test]
    fn ring_only_depth_coverage_preserves_far_plane_and_walkthrough_3() {
        let entries = [make_entry(RenderableType::RingSystem, 0.01, 500_000.0)];
        let parts = build_depth_partitions(&entries, None, None);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].near_z.to_bits(), entries[0].near_z.to_bits());
        assert!(parts[0].far_z < entries[0].far_z);

        let ext = build_depth_partitions(&entries, Some(-0.001), Some(-600_000.0));
        assert_eq!(ext.len(), 1);
        assert_eq!(ext[0].near_z.to_bits(), (-0.001_f32).to_bits());
        assert_eq!(ext[0].far_z.to_bits(), (-600_000.0_f32).to_bits());

        // Walkthrough 3 regression test (#2785 / #2786)
        let intervals = partition_depth_intervals(&[DepthExtent {
            near: 100_000.0,
            far: 250_000.0,
            is_ring: true,
        }]);
        assert!(!intervals.is_empty());
        let covered_far = intervals.iter().map(|i| i.far).fold(0.0_f64, f64::max);
        assert!(covered_far >= 250_000.0);
    }

    #[test]
    fn points_on_ring_near_bound_and_emitted_orbit_segments_stay_inside_clip_interval() {
        let mut entries = [
            make_entry(RenderableType::RingSystem, 1.0, 10.0),
            make_entry(RenderableType::Star, 1.0, 1.0),
        ];
        entries[1].disc_size_in_pixels = 0.5;

        let parts = build_depth_partitions(&entries, Some(-0.1), None);
        let groups = partition_render_list(&entries, &parts);
        assert!(groups.last().is_some_and(|g| g.contains(&1)));
        if let Some(part) = parts.last() {
            let proj = perspective(90.0, 1.0, f64::from(-part.near_z), f64::from(-part.far_z));
            let clip = proj * DVec4::new(0.0, 0.0, f64::from(entries[1].near_z), 1.0);
            assert!(clip.z >= -clip.w && clip.z <= clip.w);
        }

        // Orbit segment behind ring near bound renders in only one interval
        let ring_scene = [
            make_entry(RenderableType::Body, 121_735.6, 300_000.0),
            make_entry(RenderableType::RingSystem, 94_010.21, 400_000.0),
        ];
        let scene_parts = build_depth_partitions(&ring_scene, Some(-0.0001), None);
        let start = DVec4::new(23_247.85, 0.0, -97_386.0, 1.0);
        let end = DVec4::new(22_408.25, 0.0, -95_696.0, 1.0);
        let mut visible = 0_u32;
        for part in &scene_parts {
            let proj = perspective(
                90.0,
                1280.0 / 720.0,
                f64::from(-part.near_z),
                f64::from(-part.far_z),
            );
            let cs = proj * start;
            let ce = proj * end;
            if cs.z >= -cs.w && cs.z <= cs.w && ce.z >= -ce.w && ce.z <= ce.w {
                visible += 1;
            }
        }
        assert_eq!(visible, 1);
    }
}
