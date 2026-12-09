//! Magnitude-sorted dynamic spatial octree for stars (`FR-027`, `#2776`).
//!
//! Matches Celestia's `StarOctree` and `StarOctreeVisibleObjectsProcessor`
//! (`src/celengine/staroctree.cpp` and `test/unit/staroctree_test.cpp`).

use alestia_astro::{abs_mag_to_irradiance, app_to_abs_mag, light_years_to_kilometers_f32};
use alestia_math::{Plane, Vec3};

use crate::star::Star;

/// Default maximum stars per octree node before splitting (matching Celestia's `75`).
pub const STAR_OCTREE_SPLIT_THRESHOLD: usize = 75;
/// Root octree half-extent in light-years.
pub const STAR_OCTREE_ROOT_SIZE: f32 = 1.0e7;
/// Luminosity decay step per octree depth level (`-2.5 * log10(1/4)`).
pub const STAR_OCTREE_MAG_DECAY: f32 = 1.505_15;

/// Visible star hit returned by [`StarOctree::query_frustum`].
#[derive(Clone, Copy, Debug)]
pub struct VisibleStar<'a> {
    /// Reference to the star in the octree.
    pub star: &'a Star,
    /// Distance from observer in light-years.
    pub distance_ly: f32,
    /// Apparent irradiance at `distance_ly` (including extinction).
    pub irradiance: f32,
}

/// Platform-independent visibility processor matching Celestia's `StarOctreeVisibleObjectsProcessor`.
#[derive(Clone, Debug)]
pub struct StarOctreeVisibleObjectsProcessor {
    observer: Vec3,
    frustum_planes: [Plane; 5],
    minimum_irradiance: f32,
}

impl StarOctreeVisibleObjectsProcessor {
    /// Construct a culling processor for `observer`, 5 frustum `planes` (inward normals),
    /// and a minimum apparent irradiance threshold.
    #[must_use]
    pub const fn new(observer: Vec3, frustum_planes: [Plane; 5], minimum_irradiance: f32) -> Self {
        Self {
            observer,
            frustum_planes,
            minimum_irradiance,
        }
    }

    /// Return `true` if an octree node centered at `center` with `half_size` and brightest
    /// contained star `exclusion_factor` (absolute magnitude) may contain visible stars.
    #[must_use]
    pub fn check_node(&self, center: Vec3, half_size: f32, exclusion_factor: f32) -> bool {
        let radius = half_size * 3.0_f32.sqrt();
        for plane in &self.frustum_planes {
            let signed = plane.signed_distance(center);
            if signed < -radius {
                return false;
            }
        }

        let dist_to_center = (center - self.observer).length();
        let min_dist = (dist_to_center - radius).max(0.0);
        if min_dist <= 0.0 {
            return true;
        }
        let max_node_irradiance =
            abs_mag_to_irradiance(exclusion_factor, light_years_to_kilometers_f32(min_dist));
        max_node_irradiance >= self.minimum_irradiance
    }

    /// Test an individual [`Star`] against the frustum and irradiance threshold.
    ///
    /// Retains stars right on the boundary (`irradiance >= minimum_irradiance`) and
    /// extinction-brightened stars (`#2776`).
    #[must_use]
    pub fn test_star<'a>(&self, star: &'a Star) -> Option<VisibleStar<'a>> {
        let pos = star.position();
        for plane in &self.frustum_planes {
            if plane.signed_distance(pos) < 0.0 {
                return None;
            }
        }
        let distance_ly = (pos - self.observer).length();
        let irradiance = star.apparent_irradiance(distance_ly);
        if irradiance >= self.minimum_irradiance {
            Some(VisibleStar {
                star,
                distance_ly,
                irradiance,
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
struct StarOctreeNode {
    center: Vec3,
    half_size: f32,
    exclusion_mag: f32,
    /// Brightest effective magnitude (including negative-extinction stars) in this subtree.
    subtree_min_mag: f32,
    has_negative_extinction: bool,
    stars: Vec<Star>,
    children: Option<Box<[Self; 8]>>,
}

impl StarOctreeNode {
    fn new(center: Vec3, half_size: f32, exclusion_mag: f32) -> Self {
        Self {
            center,
            half_size,
            exclusion_mag,
            subtree_min_mag: f32::INFINITY,
            has_negative_extinction: false,
            stars: Vec::new(),
            children: None,
        }
    }

    fn insert(&mut self, star: Star, split_threshold: usize, depth: u32) {
        self.subtree_min_mag = self.subtree_min_mag.min(star.abs_mag());
        if star.extinction() < 0.0 {
            self.has_negative_extinction = true;
        }

        if star.abs_mag() <= self.exclusion_mag || depth >= 18 || self.half_size <= 1.0 {
            self.stars.push(star);
            return;
        }

        if self.children.is_none() {
            if self.stars.len() < split_threshold {
                self.stars.push(star);
                return;
            }
            self.split(split_threshold, depth);
        }

        if let Some(children) = self.children.as_mut() {
            let idx = octant_index(self.center, star.position());
            children[idx].insert(star, split_threshold, depth + 1);
        }
    }

    fn split(&mut self, split_threshold: usize, depth: u32) {
        let child_half = self.half_size * 0.5;
        let child_mag = self.exclusion_mag + STAR_OCTREE_MAG_DECAY;
        let c = self.center;
        let children = Box::new([
            Self::new(
                Vec3::new(c.x - child_half, c.y - child_half, c.z - child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x + child_half, c.y - child_half, c.z - child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x - child_half, c.y + child_half, c.z - child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x + child_half, c.y + child_half, c.z - child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x - child_half, c.y - child_half, c.z + child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x + child_half, c.y - child_half, c.z + child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x - child_half, c.y + child_half, c.z + child_half),
                child_half,
                child_mag,
            ),
            Self::new(
                Vec3::new(c.x + child_half, c.y + child_half, c.z + child_half),
                child_half,
                child_mag,
            ),
        ]);
        self.children = Some(children);

        let existing = std::mem::take(&mut self.stars);
        for s in existing {
            if s.abs_mag() <= self.exclusion_mag {
                self.stars.push(s);
            } else if let Some(ch) = self.children.as_mut() {
                let idx = octant_index(self.center, s.position());
                ch[idx].insert(s, split_threshold, depth + 1);
            }
        }
    }

    fn query<'a>(
        &'a self,
        processor: &StarOctreeVisibleObjectsProcessor,
        out: &mut Vec<VisibleStar<'a>>,
    ) {
        let effective_mag = if self.has_negative_extinction {
            f32::NEG_INFINITY
        } else {
            self.subtree_min_mag
        };
        if !processor.check_node(self.center, self.half_size, effective_mag) {
            return;
        }
        for star in &self.stars {
            if let Some(hit) = processor.test_star(star) {
                out.push(hit);
            }
        }
        if let Some(children) = self.children.as_deref() {
            for child in children {
                child.query(processor, out);
            }
        }
    }

    fn node_count(&self) -> usize {
        1 + self
            .children
            .as_ref()
            .map_or(0, |children| children.iter().map(Self::node_count).sum())
    }

    fn star_count(&self) -> usize {
        self.stars.len()
            + self
                .children
                .as_ref()
                .map_or(0, |children| children.iter().map(Self::star_count).sum())
    }
}

fn octant_index(center: Vec3, pos: Vec3) -> usize {
    usize::from(pos.x >= center.x)
        | (usize::from(pos.y >= center.y) << 1)
        | (usize::from(pos.z >= center.z) << 2)
}

/// Dynamic magnitude-sorted spatial octree for fast frustum + irradiance star culling (`FR-027`).
#[derive(Clone, Debug)]
pub struct StarOctree {
    root: StarOctreeNode,
}

impl StarOctree {
    /// Build a [`StarOctree`] from a collection of [`Star`]s with configurable `split_threshold`.
    #[must_use]
    pub fn build(stars: Vec<Star>, split_threshold: usize) -> Self {
        let root_mag = app_to_abs_mag(6.0, f64::from(STAR_OCTREE_ROOT_SIZE) * 3.0_f64.sqrt());
        let mut root = StarOctreeNode::new(Vec3::splat(1000.0), STAR_OCTREE_ROOT_SIZE, root_mag);
        let threshold = split_threshold.max(1);
        for star in stars {
            root.insert(star, threshold, 0);
        }
        Self { root }
    }

    /// Total number of octree nodes.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.root.node_count()
    }

    /// Total number of stars stored in the octree.
    #[must_use]
    pub fn star_count(&self) -> usize {
        self.root.star_count()
    }

    /// Query all stars visible to `processor`.
    #[must_use]
    pub fn query_frustum<'a>(
        &'a self,
        processor: &StarOctreeVisibleObjectsProcessor,
    ) -> Vec<VisibleStar<'a>> {
        let mut out = Vec::new();
        self.root.query(processor, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::{LY_PER_PARSEC, SOLAR_ABSMAG, mag_to_irradiance};
    use proptest::prelude::*;

    use crate::star::StarDetails;

    use super::*;

    fn all_visible_planes() -> [Plane; 5] {
        [Plane::new(Vec3::Z, 1_000_000.0); 5]
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "f32 light-years per parsec constant for star octree tests"
    )]
    const fn ly_per_parsec_f32() -> f32 {
        LY_PER_PARSEC as f32
    }

    #[test]
    fn magnitude_prefilter_retains_boundary_and_extinction_brightened_stars() {
        let ly_pc = ly_per_parsec_f32();
        let mut star = Star::new(
            1,
            Vec3::new(ly_pc, 0.0, 0.0),
            f32::MIN_POSITIVE,
            StarDetails::default(),
        );
        let dist = star.position().length();
        let min_irr = abs_mag_to_irradiance(0.0, light_years_to_kilometers_f32(dist));
        let proc =
            StarOctreeVisibleObjectsProcessor::new(Vec3::ZERO, all_visible_planes(), min_irr);
        assert!((star.apparent_magnitude(dist) - (-5.0)).abs() < 1e-6);
        assert_eq!(star.apparent_irradiance(dist).to_bits(), min_irr.to_bits());
        assert!(proc.check_node(star.position(), 0.0, 0.0));
        assert!(proc.test_star(&star).is_some());

        star.set_abs_mag(100.0);
        assert!(proc.test_star(&star).is_none());

        // Extinction-brightened star is never discarded
        let base_irr = mag_to_irradiance(4.0);
        let proc4 =
            StarOctreeVisibleObjectsProcessor::new(Vec3::ZERO, all_visible_planes(), base_irr);
        for distance in [0.5_f32, 10.0] {
            let mut ext_star = Star::new(
                2,
                Vec3::new(distance, 0.0, 0.0),
                20.0,
                StarDetails::default(),
            );
            ext_star.set_extinction(-100.0);
            assert!(ext_star.apparent_irradiance(distance) >= base_irr);
            assert!(proc4.test_star(&ext_star).is_some());
        }
    }

    #[test]
    fn extinction_corrections_preserve_finite_and_conservative_irradiance() {
        let ly_pc = ly_per_parsec_f32();
        for (abs_mag, extinction, distance) in [
            (20.0_f32, -10.0_f32, 10.0_f32),
            (-80.0, 12.0, 10.0),
            (120.0, -12.0, 10.0),
            (116.0, -35.0, ly_pc),
            (-100.0, 0.0, 10_000.0),
            (-100.0, 0.001, 10_000.0),
            (-100.0, 12.0, 10.0),
        ] {
            let mut star = Star::new(
                1,
                Vec3::new(distance, 0.0, 0.0),
                abs_mag,
                StarDetails::default(),
            );
            star.set_extinction(extinction);
            let expected = mag_to_irradiance(star.apparent_magnitude(distance));
            let actual = star.apparent_irradiance(distance);
            assert!(expected.is_finite() && expected > 0.0);
            assert!(actual.is_finite());
            assert!((actual / expected - 1.0).abs() < 1e-4);
        }

        // Positive extinction remains conservative
        for mag in [0.0_f32, SOLAR_ABSMAG, 20.0] {
            for dist in [0.5_f32, ly_pc, 10.0] {
                let mut star = Star::new(1, Vec3::new(dist, 0.0, 0.0), mag, StarDetails::default());
                let unext = star.apparent_irradiance(dist);
                for ext in [f32::MIN_POSITIVE, 0.0001, 0.1] {
                    star.set_extinction(ext);
                    let irr = star.apparent_irradiance(dist);
                    assert!(irr.is_finite() && irr > 0.0 && irr <= unext);
                    let proc = StarOctreeVisibleObjectsProcessor::new(
                        Vec3::ZERO,
                        all_visible_planes(),
                        irr,
                    );
                    assert!(proc.check_node(star.position(), 0.0, mag));
                    assert!(proc.test_star(&star).is_some());
                }
            }
        }
    }

    proptest! {
        #[test]
        fn octree_query_matches_brute_force_linear_scan(
            coords in prop::collection::vec((-500.0_f32..500.0, -500.0_f32..500.0, -500.0_f32..500.0, -5.0_f32..15.0), 1..60),
            limit_mag in 2.0_f32..10.0,
        ) {
            let stars: Vec<Star> = coords
                .into_iter()
                .enumerate()
                .map(|(i, (x, y, z, mag))| {
                    #[expect(clippy::cast_possible_truncation, reason = "small proptest vec")]
                    Star::new(i as u32, Vec3::new(x, y, z), mag, StarDetails::default())
                })
                .collect();
            let planes = [
                Plane::new(Vec3::X, 250.0),
                Plane::new(-Vec3::X, 250.0),
                Plane::new(Vec3::Y, 250.0),
                Plane::new(-Vec3::Y, 250.0),
                Plane::new(Vec3::Z, 250.0),
            ];
            let proc = StarOctreeVisibleObjectsProcessor::new(
                Vec3::ZERO,
                planes,
                mag_to_irradiance(limit_mag),
            );

            let mut expected: Vec<u32> = stars
                .iter()
                .filter_map(|s| proc.test_star(s).map(|hit| hit.star.catalog_number()))
                .collect();
            expected.sort_unstable();

            let octree = StarOctree::build(stars, 8);
            let mut actual: Vec<u32> = octree
                .query_frustum(&proc)
                .into_iter()
                .map(|hit| hit.star.catalog_number())
                .collect();
            actual.sort_unstable();

            prop_assert_eq!(actual, expected);
        }
    }
}
