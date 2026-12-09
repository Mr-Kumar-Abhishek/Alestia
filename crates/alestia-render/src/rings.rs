//! Planetary ring geometry, optical-depth shading, mutual planet/ring shadows, and
//! `#2785`/`#2786` depth-partition entry generation (`FR-035`, `US-S8-03`).

use std::f32::consts::TAU;

use alestia_engine::{RenderListEntry, RenderableType};
use glam::{Vec2, Vec3, Vec4};

use crate::planet::LightSource;

/// Interleaved planetary ring vertex (`20` bytes = `5 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingVertex {
    /// Local body-space position in the equatorial `XZ` plane (`y = 0`).
    pub position: Vec3,
    /// Radial texture coordinate `u in [0, 1]` (`0` = inner edge, `1` = outer edge) and azimuth `v`.
    pub uv: Vec2,
}

impl RingVertex {
    /// Byte stride of one packed [`RingVertex`].
    pub const BYTE_STRIDE: usize = 20;

    /// Serialize into 20 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.uv.x,
            self.uv.y,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Generated planar annulus mesh for a planetary ring system.
#[derive(Clone, Debug, PartialEq)]
pub struct RingGeometry {
    /// Inner ring radius (same length units as planet radius).
    pub inner_radius: f32,
    /// Outer ring radius (`> inner_radius`).
    pub outer_radius: f32,
    /// Interleaved ring vertices.
    pub vertices: Vec<RingVertex>,
    /// Triangle index buffer.
    pub indices: Vec<u32>,
}

impl RingGeometry {
    /// Generate an equatorial annulus mesh (`y = 0`) with `segments >= 8` azimuthal slices.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "segment index converts cleanly to f32 azimuth fraction"
    )]
    pub fn generate(inner_radius: f32, outer_radius: f32, segments: u32) -> Self {
        let segs = segments.max(8);
        let r_in = inner_radius.abs().max(1.0e-5);
        let r_out = outer_radius.abs().max(r_in * 1.001);

        let mut vertices = Vec::with_capacity(((segs + 1) * 2) as usize);
        let mut indices = Vec::with_capacity((segs * 6) as usize);

        for i in 0..=segs {
            let v = (i as f32) / (segs as f32);
            let angle = v * TAU;
            let cos_a = angle.cos();
            let sin_a = angle.sin();

            vertices.push(RingVertex {
                position: Vec3::new(r_in * cos_a, 0.0, r_in * sin_a),
                uv: Vec2::new(0.0, v),
            });
            vertices.push(RingVertex {
                position: Vec3::new(r_out * cos_a, 0.0, r_out * sin_a),
                uv: Vec2::new(1.0, v),
            });
        }

        for i in 0..segs {
            let base = i * 2;
            indices.extend_from_slice(&[
                base,
                base + 1,
                base + 2,
                base + 2,
                base + 1,
                base + 3,
            ]);
        }

        Self {
            inner_radius: r_in,
            outer_radius: r_out,
            vertices,
            indices,
        }
    }

    /// Pack all vertices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * RingVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }

    /// Pack all indices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_index_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.indices.len() * 4);
        for &idx in &self.indices {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
        bytes
    }
}

/// Compute the shadow attenuation `[0.0, 1.0]` cast by an oblate planet centered at the
/// origin onto `ring_point` (in body space, equatorial `XZ` plane) from `light` (`FR-035`).
///
/// `semi_axes` holds the planet ellipsoid radii `(a, b, c)`. Returns `0.0` deep inside
/// the planet's shadow cylinder and `1.0` on the sunlit ring arc.
#[must_use]
pub fn planet_shadow_on_ring(ring_point: Vec3, light: &LightSource, semi_axes: Vec3) -> f32 {
    let inv_axes = Vec3::new(
        1.0 / semi_axes.x.abs().max(1.0e-5),
        1.0 / semi_axes.y.abs().max(1.0e-5),
        1.0 / semi_axes.z.abs().max(1.0e-5),
    );
    // Transform into unit-sphere ellipsoid space so intersection is exact for oblate giants (Saturn).
    let p = ring_point * inv_axes;
    let l = (light.direction * inv_axes).normalize_or_zero();
    let proj = p.dot(l);
    // Point is on the sunward side of the planet; planet cannot shadow it.
    if proj >= 0.0 {
        return 1.0;
    }

    let dist_to_axis = (p - l * proj).length();
    // Soft penumbra width proportional to solar angular radius * distance behind planet.
    let penumbra_half = ((-proj) * light.apparent_radius_rad.max(0.0)).max(0.005);
    let inner = (1.0 - penumbra_half).max(0.0);
    let outer = 1.0 + penumbra_half;
    if dist_to_axis <= inner {
        0.0
    } else if dist_to_axis >= outer {
        1.0
    } else {
        let t = ((dist_to_axis - inner) / (outer - inner)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Compute the shadow transmission `[0.0, 1.0]` cast by equatorial rings (`y = 0`,
/// `inner_radius..=outer_radius`) onto `surface_point` on the planet (`FR-035`).
///
/// `sample_ring_alpha(u)` maps normalized radial coordinate `u in [0, 1]` to ring optical
/// alpha in `[0.0, 1.0]`. Returns `1.0` when the light ray misses the rings.
#[must_use]
pub fn ring_shadow_on_planet<F>(
    surface_point: Vec3,
    light_dir: Vec3,
    inner_radius: f32,
    outer_radius: f32,
    sample_ring_alpha: F,
) -> f32
where
    F: Fn(f32) -> f32,
{
    let l = light_dir.normalize_or_zero();
    if l.y.abs() < 1.0e-6 {
        return 1.0;
    }
    // Ray P(t) = surface_point + t * l crosses equatorial ring plane y = 0 at t = -P.y / l.y.
    let t = -surface_point.y / l.y;
    if t <= 0.0 {
        return 1.0;
    }
    let hit = surface_point + l * t;
    let r = hit.x.hypot(hit.z);
    if r < inner_radius || r > outer_radius || outer_radius <= inner_radius {
        return 1.0;
    }
    let u = ((r - inner_radius) / (outer_radius - inner_radius)).clamp(0.0, 1.0);
    let ring_alpha = sample_ring_alpha(u).clamp(0.0, 1.0);
    // Optical transmission through ring particles with slight grazing-angle thickening.
    let sin_elev = l.y.abs().max(0.08);
    let optical_depth = (-((1.0 - ring_alpha).max(1.0e-4)).ln()) / sin_elev;
    (-optical_depth).exp().clamp(0.0, 1.0)
}

/// Shade a planetary ring fragment in linear HDR space with optical-depth alpha,
/// forward/back scattering, and planet-on-ring shadow (`FR-035`).
#[must_use]
pub fn shade_ring_fragment(
    ring_point: Vec3,
    view_dir: Vec3,
    ring_tex_linear: Vec4,
    ring_tint: Vec3,
    planet_semi_axes: Vec3,
    lights: &[LightSource],
) -> Vec4 {
    let v = view_dir.normalize_or_zero();
    // Slant optical depth brightens ring opacity when viewed at low inclination.
    let base_alpha = ring_tex_linear.w.clamp(0.0, 1.0);
    let sin_view = v.y.abs().max(0.08);
    let effective_alpha = if base_alpha >= 0.999 {
        1.0
    } else {
        1.0 - (1.0 - base_alpha).powf(1.0 / sin_view)
    };

    let mut radiance = Vec3::ZERO;
    for light in lights {
        let l = light.direction.normalize_or_zero();
        let shadow = planet_shadow_on_ring(ring_point, light, planet_semi_axes);
        // Phase function combining back-scattering (opposition surge) and forward translucency.
        let cos_phase = l.dot(v).clamp(-1.0, 1.0);
        let phase = 0.55 + 0.35 * (0.5 * (cos_phase + 1.0)) + 0.10 * (1.0 - cos_phase.abs());
        radiance += ring_tex_linear.truncate() * ring_tint * light.color * (shadow * phase);
    }

    Vec4::new(radiance.x, radiance.y, radiance.z, effective_alpha)
}

/// Build depth-partition-safe [`RenderListEntry`]s for a planet and its spanning
/// [`RenderableType::RingSystemFar`] / [`RenderableType::RingSystemNear`] halves
/// (`#2785`, `#2786`, `US-S8-03`).
///
/// Guarantees that the outer ring extent is preserved across low-precision depth
/// intervals so Saturn's far ring ansa is never clipped during transit renders.
#[must_use]
pub fn ring_system_render_entries(
    planet_distance: f32,
    planet_radius: f32,
    ring_outer_radius: f32,
    planet_disc_px: f32,
) -> [RenderListEntry; 3] {
    let near_ring = (planet_distance - ring_outer_radius).max(1.0e-3);
    let far_ring = planet_distance + ring_outer_radius;
    let near_planet = (planet_distance - planet_radius).max(1.0e-3);
    let far_planet = planet_distance + planet_radius;
    let ring_px = planet_disc_px * (ring_outer_radius / planet_radius.max(1.0e-3));

    [
        RenderListEntry::from_distances(
            RenderableType::RingSystemFar,
            planet_distance,
            far_ring,
            ring_px,
        ),
        RenderListEntry::from_distances(
            RenderableType::Body,
            near_planet,
            far_planet,
            planet_disc_px,
        ),
        RenderListEntry::from_distances(
            RenderableType::RingSystemNear,
            near_ring,
            planet_distance,
            ring_px,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use crate::queue::{CameraProjection, FrameRenderPlan};

    use super::*;

    #[test]
    fn ring_geometry_builds_valid_annulus_and_uvs() {
        let geom = RingGeometry::generate(74_500.0, 140_220.0, 64);
        assert_eq!(geom.vertices.len(), 65 * 2);
        assert_eq!(geom.indices.len(), 64 * 6);
        assert_eq!(geom.pack_vertex_bytes().len(), geom.vertices.len() * RingVertex::BYTE_STRIDE);

        for v in &geom.vertices {
            let r = v.position.x.hypot(v.position.z);
            assert!(v.position.y == 0.0);
            if v.uv.x == 0.0 {
                assert!((r - 74_500.0).abs() < 1.0);
            } else {
                assert!((r - 140_220.0).abs() < 1.0);
            }
        }
    }

    #[test]
    fn mutual_planet_and_ring_shadows_darken_expected_regions() {
        let saturn_axes = Vec3::new(60_268.0, 54_364.0, 60_268.0);
        let light = LightSource {
            direction: Vec3::new(1.0, 0.25, 0.0).normalize(),
            color: Vec3::ONE,
            apparent_radius_rad: 0.000_5,
        };

        // Ring point directly behind Saturn along -light_dir is in deep planet shadow.
        let behind_point = Vec3::new(-90_000.0, 0.0, 0.0);
        let sunlit_point = Vec3::new(90_000.0, 0.0, 0.0);
        assert!(planet_shadow_on_ring(behind_point, &light, saturn_axes) < 0.05);
        assert_eq!(planet_shadow_on_ring(sunlit_point, &light, saturn_axes), 1.0);

        // Southern-hemisphere point looking up toward a northern sun sees ring shadow.
        let south_surface = Vec3::new(30_000.0, -25_000.0, 0.0);
        let north_surface = Vec3::new(30_000.0, 25_000.0, 0.0);
        let south_atten = ring_shadow_on_planet(
            south_surface,
            light.direction,
            74_500.0,
            140_220.0,
            |_| 0.8,
        );
        let north_atten = ring_shadow_on_planet(
            north_surface,
            light.direction,
            74_500.0,
            140_220.0,
            |_| 0.8,
        );
        assert!(south_atten < 0.1);
        assert_eq!(north_atten, 1.0);
    }

    #[test]
    fn saturn_ring_transit_preserves_outer_far_clip_plane_through_render_plan() {
        let entries = ring_system_render_entries(500_000.0, 60_268.0, 140_220.0, 250.0);
        let plan = FrameRenderPlan::build(&entries, &CameraProjection::default());
        assert!(!plan.is_empty());
        assert!(plan.is_contiguous_back_to_front());

        let ring_far_covered = plan
            .passes()
            .iter()
            .filter(|p| p.entry_indices.contains(&0))
            .map(|p| p.far_distance)
            .fold(0.0_f32, f32::max);
        assert!(
            ring_far_covered >= 500_000.0 + 140_220.0,
            "Saturn far ring clipped at {ring_far_covered}"
        );
    }
}
