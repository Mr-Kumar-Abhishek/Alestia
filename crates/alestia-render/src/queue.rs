//! Depth-partitioned multi-interval render queue orchestration (`FR-029`, `FR-032`, `US-S7-04`).
//!
//! Splits a scene's [`RenderListEntry`]s into contiguous back-to-front depth intervals
//! using [`alestia_engine::build_depth_partitions`] and [`alestia_engine::partition_render_list`],
//! producing one [`IntervalPass`] per slice with its own right-handed `wgpu` `[0, 1]`
//! projection matrix and explicit depth-clear / color-load instructions.

use alestia_engine::{
    DepthBufferPartition, RenderListEntry, build_depth_partitions, partition_render_list,
};
use glam::Mat4;

/// Camera parameters needed to compute per-interval projection matrices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraProjection {
    /// Vertical field of view in radians (`0 < fovy_rad < PI`).
    pub fovy_rad: f32,
    /// Viewport width divided by height (`> 0`).
    pub aspect: f32,
    /// Optional external nearest clip plane (negative view-space Z).
    pub min_near_z: Option<f32>,
    /// Optional external farthest clip plane (negative view-space Z).
    pub max_far_z: Option<f32>,
}

impl Default for CameraProjection {
    fn default() -> Self {
        Self {
            fovy_rad: 45.0_f32.to_radians(),
            aspect: 16.0 / 9.0,
            min_near_z: None,
            max_far_z: None,
        }
    }
}

/// One back-to-front depth-partitioned render pass in a [`FrameRenderPlan`].
#[derive(Clone, Debug, PartialEq)]
pub struct IntervalPass {
    /// 0-based index in back-to-front execution order (`0` is farthest).
    pub index: usize,
    /// View-space depth partition (`far_z < near_z < 0`).
    pub partition: DepthBufferPartition,
    /// Positive near plane distance (`-partition.near_z`).
    pub near_distance: f32,
    /// Positive far plane distance (`-partition.far_z`).
    pub far_distance: f32,
    /// Right-handed perspective projection mapping `[near, far]` into `wgpu` NDC `z in [0, 1]`.
    pub projection: Mat4,
    /// Clear the HDR color buffer at the start of this pass (only `true` for pass `0`).
    pub clear_color: bool,
    /// Clear the depth buffer at the start of this pass (always `true` for every interval).
    pub clear_depth: bool,
    /// Indices into the frame's `RenderListEntry` slice, sorted back-to-front for compositing.
    pub entry_indices: Vec<usize>,
}

/// Complete back-to-front multi-interval render plan for one frame (`US-S7-04`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameRenderPlan {
    passes: Vec<IntervalPass>,
}

impl FrameRenderPlan {
    /// Build a multi-interval [`FrameRenderPlan`] covering `entries` without Z-fighting.
    ///
    /// Pass `0` (farthest) clears both the linear HDR color target and the depth buffer;
    /// each subsequent closer interval preserves the accumulated HDR color (`clear_color = false`)
    /// and resets the depth buffer (`clear_depth = true`) to full 32-bit precision over its
    /// tighter `[near_distance, far_distance]` slice.
    #[must_use]
    pub fn build(entries: &[RenderListEntry], camera: &CameraProjection) -> Self {
        let partitions = build_depth_partitions(entries, camera.min_near_z, camera.max_far_z);
        let grouped = partition_render_list(entries, &partitions);

        let mut passes = Vec::with_capacity(partitions.len());
        for (index, (partition, entry_indices)) in
            partitions.into_iter().zip(grouped.into_iter()).enumerate()
        {
            let near_distance = (-partition.near_z).max(1.0e-6);
            let far_distance = (-partition.far_z).max(near_distance * 1.0001);
            let projection =
                perspective_wgpu(camera.fovy_rad, camera.aspect, near_distance, far_distance);
            passes.push(IntervalPass {
                index,
                partition,
                near_distance,
                far_distance,
                projection,
                clear_color: index == 0,
                clear_depth: true,
                entry_indices,
            });
        }

        Self { passes }
    }

    /// Borrow the ordered back-to-front [`IntervalPass`] list.
    #[must_use]
    pub fn passes(&self) -> &[IntervalPass] {
        &self.passes
    }

    /// Number of depth-partition passes in this frame.
    #[must_use]
    pub fn len(&self) -> usize {
        self.passes.len()
    }

    /// Return `true` when there are no scheduled passes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }

    /// Verify that all adjacent passes are contiguous and strictly ordered back-to-front.
    #[must_use]
    pub fn is_contiguous_back_to_front(&self) -> bool {
        self.passes.windows(2).all(|pair| {
            let far_pass = &pair[0];
            let near_pass = &pair[1];
            far_pass.near_distance > 0.0
                && near_pass.near_distance > 0.0
                && (far_pass.near_distance - near_pass.far_distance).abs()
                    <= 1.0e-4 * far_pass.near_distance.max(1.0)
                && near_pass.near_distance < far_pass.near_distance
        })
    }
}

/// Construct a right-handed perspective projection matrix for `wgpu` clip space (`z in [0, 1]`).
#[must_use]
pub fn perspective_wgpu(fovy_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let clamped_fovy = fovy_rad.clamp(1.0e-4, std::f32::consts::PI - 1.0e-4);
    let safe_aspect = aspect.max(1.0e-4);
    let safe_near = near.max(1.0e-6);
    let safe_far = far.max(safe_near * 1.0001);
    Mat4::perspective_rh(clamped_fovy, safe_aspect, safe_near, safe_far)
}

#[cfg(test)]
mod tests {
    use alestia_engine::RenderableType;
    use glam::Vec4;

    use super::*;

    #[test]
    fn perspective_wgpu_maps_near_to_zero_and_far_to_one() {
        let near = 10.0_f32;
        let far = 1000.0_f32;
        let proj = perspective_wgpu(45.0_f32.to_radians(), 16.0 / 9.0, near, far);

        let near_clip = proj * Vec4::new(0.0, 0.0, -near, 1.0);
        let near_ndc_z = near_clip.z / near_clip.w;
        assert!(
            near_ndc_z.abs() < 1.0e-5,
            "expected near z=0, got {near_ndc_z}"
        );

        let far_clip = proj * Vec4::new(0.0, 0.0, -far, 1.0);
        let far_ndc_z = far_clip.z / far_clip.w;
        assert!(
            (far_ndc_z - 1.0).abs() < 1.0e-5,
            "expected far z=1, got {far_ndc_z}"
        );
    }

    #[test]
    fn multi_interval_plan_orders_back_to_front_and_clears_depth_per_interval() {
        let entries = [
            // Near spacecraft at 1..5 km
            RenderListEntry::from_distances(RenderableType::Body, 1.0, 5.0, 80.0),
            // Planet + spanning rings at 100_000..250_000 km
            RenderListEntry::from_distances(RenderableType::Body, 120_000.0, 140_000.0, 200.0),
            RenderListEntry::from_distances(
                RenderableType::RingSystem,
                100_000.0,
                250_000.0,
                400.0,
            ),
            // Distant moon at 1_000_000..1_005_000 km
            RenderListEntry::from_distances(RenderableType::Body, 1_000_000.0, 1_005_000.0, 30.0),
        ];

        let plan = FrameRenderPlan::build(&entries, &CameraProjection::default());
        assert!(plan.len() >= 3);
        assert!(plan.is_contiguous_back_to_front());

        // Only pass 0 clears color; every pass clears depth for Z-precision.
        for (idx, pass) in plan.passes().iter().enumerate() {
            assert_eq!(pass.index, idx);
            assert_eq!(pass.clear_color, idx == 0);
            assert!(pass.clear_depth);
            assert!(pass.near_distance < pass.far_distance);
        }

        // The planetary ring entry (index 2) is covered without far-clipping.
        let ring_max_far = plan
            .passes()
            .iter()
            .filter(|p| p.entry_indices.contains(&2))
            .map(|p| p.far_distance)
            .fold(0.0_f32, f32::max);
        assert!(ring_max_far >= 250_000.0);
    }
}
