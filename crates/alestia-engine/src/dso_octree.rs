//! Magnitude-sorted dynamic spatial octree and flux response for Deep Sky Objects (`FR-027`).
//!
//! Matches Celestia's `DSOOctree`, `DSOOctreeVisibleObjectsProcessor`, `DSOOctreeCloseObjectsProcessor`,
//! `dsoIrradianceScale`, and `dsoDisplayBrightness` (`test/unit/dsooctree_test.cpp`).

use alestia_astro::{
    LN_MAG, LY_PER_10PARSEC, abs_mag_to_irradiance, app_to_abs_mag, light_years_to_kilometers,
};
use alestia_math::DVec3;

use crate::dso::{DSO_DEFAULT_ABS_MAGNITUDE, DeepSkyObject};

/// Double-precision frustum plane (`normal · point + offset >= 0` is inside) for DSO culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DsoPlane {
    /// Unit inward-pointing plane normal.
    pub normal: DVec3,
    /// Signed plane offset.
    pub offset: f64,
}

impl DsoPlane {
    /// Construct a [`DsoPlane`] from `normal` and `offset`.
    #[must_use]
    pub const fn new(normal: DVec3, offset: f64) -> Self {
        Self { normal, offset }
    }

    /// Signed distance from `point` to this plane (`>= 0` on the visible side).
    #[must_use]
    pub fn signed_distance(self, point: DVec3) -> f64 {
        self.normal.dot(point) + self.offset
    }
}

/// Default split threshold for [`DsoOctree`] nodes.
pub const DSO_OCTREE_SPLIT_THRESHOLD: usize = 10;
/// Root octree half-extent in light-years (`1e10` LY).
pub const DSO_OCTREE_ROOT_SIZE: f64 = 1.0e10;
/// Magnitude decay per octree depth level.
pub const DSO_OCTREE_MAG_DECAY: f32 = 0.5;

/// Visible DSO hit returned by [`DsoOctree::query_frustum`] or [`DsoOctree::query_close`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibleDso<'a> {
    /// Reference to the matched [`DeepSkyObject`].
    pub object: &'a DeepSkyObject,
    /// Distance from observer to bounding sphere surface (`dist - radius`, may be negative inside).
    pub distance_ly: f64,
    /// Apparent irradiance (`+inf` for uncalibrated [`DSO_DEFAULT_ABS_MAGNITUDE`] objects).
    pub irradiance: f32,
}

/// Compute apparent irradiance of a [`DeepSkyObject`] at `distance_ly`, handling uncalibrated DSOs.
#[must_use]
pub fn dso_apparent_irradiance(object: &DeepSkyObject, distance_ly: f64) -> f32 {
    if object.abs_mag <= DSO_DEFAULT_ABS_MAGNITUDE {
        return f32::INFINITY;
    }
    object.apparent_irradiance(distance_ly)
}

/// Logarithmic irradiance scale factor matching Celestia's `detail::dsoIrradianceScale`.
#[must_use]
pub fn dso_irradiance_scale(distance_ly: f64) -> f64 {
    if distance_ly >= LY_PER_10PARSEC {
        let ratio = distance_ly / LY_PER_10PARSEC;
        -2.0 * ratio.ln()
    } else {
        let delta_mag = 4.0 * (distance_ly / LY_PER_10PARSEC - 1.0).tanh();
        -delta_mag / f64::from(LN_MAG)
    }
}

/// Display brightness curve matching Celestia's `detail::dsoDisplayBrightness`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "DSO display brightness is an f32 shader factor matching Celestia"
)]
pub fn dso_display_brightness(
    log_ref_irradiance: f64,
    log_scale: f64,
    log_avg_irradiance: f64,
    log_faintest_irradiance: f64,
    gain: f32,
) -> f32 {
    let ln_mag = f64::from(LN_MAG);
    let abs_mag = -log_ref_irradiance * ln_mag;
    let avg_mag = -log_avg_irradiance * ln_mag;
    let faintest_mag = -log_faintest_irradiance * ln_mag;
    let apparent_mag = -(log_ref_irradiance + log_scale) * ln_mag;
    let r = abs_mag / avg_mag;
    let denom = abs_mag - faintest_mag;
    let brightness = if denom.abs() < 1e-12 {
        r
    } else {
        r - (r - 0.2) * (abs_mag - apparent_mag) / denom
    };
    ((brightness.max(0.0)) as f32) * gain
}

/// Frustum and irradiance culling processor matching `DSOOctreeVisibleObjectsProcessor`.
#[derive(Clone, Debug)]
pub struct DsoOctreeVisibleObjectsProcessor {
    observer: DVec3,
    frustum_planes: [DsoPlane; 5],
    minimum_irradiance: f32,
}

impl DsoOctreeVisibleObjectsProcessor {
    /// Create a DSO frustum/irradiance processor.
    #[must_use]
    pub const fn new(
        observer: DVec3,
        frustum_planes: [DsoPlane; 5],
        minimum_irradiance: f32,
    ) -> Self {
        Self {
            observer,
            frustum_planes,
            minimum_irradiance,
        }
    }

    /// Return `true` if a node at `center` with `half_size` and brightest `exclusion_mag` is visible.
    #[must_use]
    pub fn check_node(&self, center: DVec3, half_size: f64, exclusion_mag: f32) -> bool {
        let radius = half_size * 3.0_f64.sqrt();
        for plane in &self.frustum_planes {
            if plane.signed_distance(center) < -radius {
                return false;
            }
        }
        if exclusion_mag <= DSO_DEFAULT_ABS_MAGNITUDE {
            return true;
        }
        let min_dist = ((center - self.observer).length() - radius).max(LY_PER_10PARSEC);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "matches Celestia f32 distance km irradiance test"
        )]
        let max_irr =
            abs_mag_to_irradiance(exclusion_mag, light_years_to_kilometers(min_dist) as f32);
        max_irr >= self.minimum_irradiance
    }

    /// Test a single [`DeepSkyObject`] against frustum planes and irradiance threshold.
    #[must_use]
    pub fn test_dso<'a>(&self, object: &'a DeepSkyObject) -> Option<VisibleDso<'a>> {
        let radius = f64::from(object.radius_ly);
        for plane in &self.frustum_planes {
            if plane.signed_distance(object.position) < -radius {
                return None;
            }
        }
        let distance_ly = (object.position - self.observer).length() - radius;
        let irradiance = dso_apparent_irradiance(object, distance_ly);
        if irradiance >= self.minimum_irradiance {
            Some(VisibleDso {
                object,
                distance_ly,
                irradiance,
            })
        } else {
            None
        }
    }
}

/// Proximity query processor matching `DSOOctreeCloseObjectsProcessor`.
#[derive(Clone, Debug)]
pub struct DsoOctreeCloseObjectsProcessor {
    observer: DVec3,
    bounding_radius_ly: f64,
}

impl DsoOctreeCloseObjectsProcessor {
    /// Construct a proximity query around `observer` within `bounding_radius_ly`.
    #[must_use]
    pub const fn new(observer: DVec3, bounding_radius_ly: f64) -> Self {
        Self {
            observer,
            bounding_radius_ly,
        }
    }

    /// Test whether `object` overlaps the query sphere around `observer`.
    #[must_use]
    pub fn test_dso<'a>(&self, object: &'a DeepSkyObject) -> Option<VisibleDso<'a>> {
        let radius = f64::from(object.radius_ly);
        let distance_ly = (object.position - self.observer).length() - radius;
        if distance_ly <= self.bounding_radius_ly {
            let irradiance = dso_apparent_irradiance(object, distance_ly);
            Some(VisibleDso {
                object,
                distance_ly,
                irradiance,
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
struct DsoOctreeNode {
    center: DVec3,
    half_size: f64,
    exclusion_mag: f32,
    subtree_min_mag: f32,
    objects: Vec<DeepSkyObject>,
    children: Option<Box<[Self; 8]>>,
}

impl DsoOctreeNode {
    fn new(center: DVec3, half_size: f64, exclusion_mag: f32) -> Self {
        Self {
            center,
            half_size,
            exclusion_mag,
            subtree_min_mag: f32::INFINITY,
            objects: Vec::new(),
            children: None,
        }
    }

    fn insert(&mut self, obj: DeepSkyObject, split_threshold: usize, depth: u32) {
        self.subtree_min_mag = self.subtree_min_mag.min(obj.abs_mag);
        if obj.abs_mag <= self.exclusion_mag || depth >= 18 || self.half_size <= 1.0 {
            self.objects.push(obj);
            return;
        }
        if self.children.is_none() {
            if self.objects.len() < split_threshold {
                self.objects.push(obj);
                return;
            }
            self.split(split_threshold, depth);
        }
        if let Some(children) = self.children.as_mut() {
            let idx = octant_index(self.center, obj.position);
            children[idx].insert(obj, split_threshold, depth + 1);
        }
    }

    fn split(&mut self, split_threshold: usize, depth: u32) {
        let h = self.half_size * 0.5;
        let mag = self.exclusion_mag + DSO_OCTREE_MAG_DECAY;
        let c = self.center;
        let children = Box::new([
            Self::new(DVec3::new(c.x - h, c.y - h, c.z - h), h, mag),
            Self::new(DVec3::new(c.x + h, c.y - h, c.z - h), h, mag),
            Self::new(DVec3::new(c.x - h, c.y + h, c.z - h), h, mag),
            Self::new(DVec3::new(c.x + h, c.y + h, c.z - h), h, mag),
            Self::new(DVec3::new(c.x - h, c.y - h, c.z + h), h, mag),
            Self::new(DVec3::new(c.x + h, c.y - h, c.z + h), h, mag),
            Self::new(DVec3::new(c.x - h, c.y + h, c.z + h), h, mag),
            Self::new(DVec3::new(c.x + h, c.y + h, c.z + h), h, mag),
        ]);
        self.children = Some(children);

        let existing = std::mem::take(&mut self.objects);
        for obj in existing {
            if obj.abs_mag <= self.exclusion_mag {
                self.objects.push(obj);
            } else if let Some(ch) = self.children.as_mut() {
                let idx = octant_index(self.center, obj.position);
                ch[idx].insert(obj, split_threshold, depth + 1);
            }
        }
    }

    fn query<'a>(
        &'a self,
        processor: &DsoOctreeVisibleObjectsProcessor,
        out: &mut Vec<VisibleDso<'a>>,
    ) {
        if !processor.check_node(self.center, self.half_size, self.subtree_min_mag) {
            return;
        }
        for obj in &self.objects {
            if let Some(hit) = processor.test_dso(obj) {
                out.push(hit);
            }
        }
        if let Some(children) = self.children.as_deref() {
            for child in children {
                child.query(processor, out);
            }
        }
    }

    fn query_close<'a>(
        &'a self,
        processor: &DsoOctreeCloseObjectsProcessor,
        out: &mut Vec<VisibleDso<'a>>,
    ) {
        let radius = self.half_size * 3.0_f64.sqrt();
        if (self.center - processor.observer).length() - radius > processor.bounding_radius_ly {
            return;
        }
        for obj in &self.objects {
            if let Some(hit) = processor.test_dso(obj) {
                out.push(hit);
            }
        }
        if let Some(children) = self.children.as_deref() {
            for child in children {
                child.query_close(processor, out);
            }
        }
    }
}

fn octant_index(center: DVec3, pos: DVec3) -> usize {
    usize::from(pos.x >= center.x)
        | (usize::from(pos.y >= center.y) << 1)
        | (usize::from(pos.z >= center.z) << 2)
}

/// Dynamic spatial octree for Deep Sky Objects (`FR-027`).
#[derive(Clone, Debug)]
pub struct DsoOctree {
    root: DsoOctreeNode,
}

impl DsoOctree {
    /// Build a [`DsoOctree`] from `objects`.
    #[must_use]
    pub fn build(objects: Vec<DeepSkyObject>, split_threshold: usize) -> Self {
        let root_mag = app_to_abs_mag(8.0, DSO_OCTREE_ROOT_SIZE * 3.0_f64.sqrt());
        let mut root = DsoOctreeNode::new(DVec3::ZERO, DSO_OCTREE_ROOT_SIZE, root_mag);
        let threshold = split_threshold.max(1);
        for obj in objects {
            root.insert(obj, threshold, 0);
        }
        Self { root }
    }

    /// Query all DSOs visible to `processor`.
    #[must_use]
    pub fn query_frustum<'a>(
        &'a self,
        processor: &DsoOctreeVisibleObjectsProcessor,
    ) -> Vec<VisibleDso<'a>> {
        let mut out = Vec::new();
        self.root.query(processor, &mut out);
        out
    }

    /// Query all DSOs within proximity of `processor`.
    #[must_use]
    pub fn query_close<'a>(
        &'a self,
        processor: &DsoOctreeCloseObjectsProcessor,
    ) -> Vec<VisibleDso<'a>> {
        let mut out = Vec::new();
        self.root.query_close(processor, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::abs_to_app_mag;
    use alestia_math::Quat;

    use crate::dso::{DsoDetails, GalaxyType};

    use super::*;

    fn visible_planes() -> [DsoPlane; 5] {
        [DsoPlane::new(DVec3::Z, 1.0e20); 5]
    }

    fn make_galaxy(pos: DVec3, radius_ly: f32, abs_mag: f32) -> DeepSkyObject {
        DeepSkyObject {
            catalog_number: 0,
            names: vec![String::from("M 31")],
            position: pos,
            orientation: Quat::IDENTITY,
            radius_ly,
            abs_mag,
            visible: true,
            clickable: true,
            info_url: None,
            details: DsoDetails::Galaxy {
                galaxy_type: GalaxyType::Sb,
                detail: 1.0,
            },
        }
    }

    #[test]
    fn dso_culling_retains_flux_boundary_close_cap_and_uncalibrated_objects() -> Result<(), String>
    {
        let planes = visible_planes();
        let obj = make_galaxy(
            DVec3::new(2.0 * LY_PER_10PARSEC + 2.0, 0.0, 0.0),
            2.0,
            -10.0,
        );
        let dist = obj.position.length() - f64::from(obj.radius_ly);
        let threshold = dso_apparent_irradiance(&obj, dist);

        let proc = DsoOctreeVisibleObjectsProcessor::new(DVec3::ZERO, planes, threshold);
        assert!(proc.check_node(obj.position, 2.0, obj.abs_mag));
        let hit = proc.test_dso(&obj).ok_or("missing boundary DSO")?;
        assert_eq!(hit.irradiance.to_bits(), threshold.to_bits());
        assert!((hit.distance_ly - dist).abs() < 1e-12);

        let stricter =
            DsoOctreeVisibleObjectsProcessor::new(DVec3::ZERO, planes, threshold.next_up());
        assert!(stricter.test_dso(&obj).is_none());

        let close = DsoOctreeCloseObjectsProcessor::new(DVec3::ZERO, 100.0);
        let close_hit = close.test_dso(&obj).ok_or("missing close DSO")?;
        assert_eq!(close_hit.irradiance.to_bits(), threshold.to_bits());

        // Close-range cap and uncalibrated DSO_DEFAULT_ABS_MAGNITUDE
        let mut near_obj = make_galaxy(DVec3::new(5.0, 0.0, 0.0), 10.0, 5.0);
        let reference = dso_apparent_irradiance(&near_obj, LY_PER_10PARSEC);
        assert_eq!(
            dso_apparent_irradiance(&near_obj, -5.0).to_bits(),
            reference.to_bits()
        );
        assert_eq!(
            dso_apparent_irradiance(&near_obj, 1.0).to_bits(),
            reference.to_bits()
        );

        let near_proc = DsoOctreeVisibleObjectsProcessor::new(DVec3::ZERO, planes, reference);
        assert!(near_proc.test_dso(&near_obj).is_some());

        near_obj.abs_mag = DSO_DEFAULT_ABS_MAGNITUDE;
        assert!(near_proc.check_node(near_obj.position, 10.0, DSO_DEFAULT_ABS_MAGNITUDE));
        let uncal = near_proc.test_dso(&near_obj).ok_or("uncalibrated hidden")?;
        assert!(uncal.irradiance.is_infinite());
        Ok(())
    }

    #[test]
    fn logarithmic_dso_flux_response_matches_upstream_display_curve() {
        let average = -19.04_f32;
        let faintest = 8.0_f32;
        let ln_mag = f64::from(LN_MAG);
        for mag in [-19.04_f32, -7.5, DSO_DEFAULT_ABS_MAGNITUDE] {
            let obj = make_galaxy(DVec3::ZERO, 1.0, mag);
            for dist in [-10.0_f64, 0.0, LY_PER_10PARSEC, 1000.0, 1.0e7] {
                #[expect(clippy::cast_possible_truncation, reason = "matches upstream doctest")]
                let apparent = if dist >= LY_PER_10PARSEC {
                    abs_to_app_mag(mag, dist)
                } else {
                    mag + (4.0 * (dist / LY_PER_10PARSEC - 1.0).tanh()) as f32
                };
                let r = mag / average;
                let expected = (r - (r - 0.2) * (mag - apparent) / (mag - faintest)).max(0.0) * 1.7;
                let actual = dso_display_brightness(
                    obj.log_reference_irradiance(),
                    dso_irradiance_scale(dist),
                    -f64::from(average) / ln_mag,
                    -f64::from(faintest) / ln_mag,
                    1.7,
                );
                assert!(actual.is_finite());
                assert!(
                    (actual - expected).abs() < 1e-3,
                    "mag={mag} dist={dist} actual={actual} expected={expected}"
                );
            }
        }
    }

    #[test]
    fn dso_octree_subdivides_queries_frustum_and_close_objects() {
        let mut objects = Vec::new();
        let signs = [
            (-1.0, -1.0, -1.0),
            (1.0, -1.0, -1.0),
            (-1.0, 1.0, -1.0),
            (1.0, 1.0, -1.0),
            (-1.0, -1.0, 1.0),
            (1.0, -1.0, 1.0),
            (-1.0, 1.0, 1.0),
            (1.0, 1.0, 1.0),
        ];
        for (idx, &(sx, sy, sz)) in signs.iter().enumerate() {
            for layer in 0_u16..3 {
                let dist = 150.0 + f64::from(layer) * 2_000.0;
                let mut g = make_galaxy(
                    DVec3::new(sx * dist, sy * dist, sz * dist),
                    20.0,
                    -18.0 + f32::from(layer) * 4.0,
                );
                g.catalog_number = u32::try_from(idx * 4 + usize::from(layer)).unwrap_or(0);
                objects.push(g);
            }
        }
        // Bright object retained at root and an uncalibrated DSO.
        let mut bright = make_galaxy(DVec3::new(40.0, 0.0, 0.0), 5.0, -60.0);
        bright.catalog_number = 900;
        objects.push(bright);
        let mut uncalibrated =
            make_galaxy(DVec3::new(25.0, 10.0, 0.0), 5.0, DSO_DEFAULT_ABS_MAGNITUDE);
        uncalibrated.catalog_number = 901;
        objects.push(uncalibrated);

        let tree = DsoOctree::build(objects.clone(), 2);

        let all_proc = DsoOctreeVisibleObjectsProcessor::new(DVec3::ZERO, visible_planes(), 0.0);
        let all_hits = tree.query_frustum(&all_proc);
        assert_eq!(all_hits.len(), objects.len());

        let pos_x_planes = [
            DsoPlane::new(DVec3::X, -1_000.0),
            DsoPlane::new(DVec3::Z, 1.0e20),
            DsoPlane::new(DVec3::Z, 1.0e20),
            DsoPlane::new(DVec3::Z, 1.0e20),
            DsoPlane::new(DVec3::Z, 1.0e20),
        ];
        let culled_proc = DsoOctreeVisibleObjectsProcessor::new(DVec3::ZERO, pos_x_planes, 0.0);
        let culled_hits = tree.query_frustum(&culled_proc);
        assert!(culled_hits.len() < all_hits.len());
        assert!(culled_hits.iter().all(|h| h.object.position.x > 0.0));

        let close_proc = DsoOctreeCloseObjectsProcessor::new(DVec3::ZERO, 300.0);
        let close_hits = tree.query_close(&close_proc);
        assert!(close_hits.len() >= 10);
        assert!(close_hits.len() < objects.len());

        // Degenerate denominator branch in dso_display_brightness (abs_mag == faintest_mag).
        let eq_val = dso_display_brightness(-1.0, 0.0, -2.0, -1.0, 1.0);
        assert!(eq_val.is_finite() && eq_val > 0.0);
    }
}
