//! `LodSphereMesh` planetary geometry, multi-light shading, and eclipse umbra/penumbra
//! shadows (`FR-034`, `US-S8-01`).
//!
//! Generates adaptive triaxial/oblate sphere meshes and UV sub-patches (for Virtual
//! Texture tiles) with orthonormal tangents, plus physical CPU reference shading for
//! diffuse/normal/specular/night-lights/cloud layers and multi-body eclipse shadows.

use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3, Vec4};

/// Maximum simultaneous eclipse shadow casters evaluated per planet pass.
pub const MAX_ECLIPSE_SHADOWS: usize = 4;

/// Interleaved planetary surface vertex (`48` bytes = `12 x f32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetVertex {
    /// Local body-space position (unit sphere scaled by semi-axes).
    pub position: Vec3,
    /// Outward unit surface normal.
    pub normal: Vec3,
    /// Orthonormal tangent `(tx, ty, tz, handedness)` for normal/bump mapping.
    pub tangent: Vec4,
    /// Equirectangular texture coordinates `u in [0, 1]`, `v in [0, 1]`.
    pub uv: Vec2,
}

impl PlanetVertex {
    /// Byte stride of one packed [`PlanetVertex`].
    pub const BYTE_STRIDE: usize = 48;

    /// Serialize into 48 little-endian bytes without `unsafe`.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; Self::BYTE_STRIDE] {
        let mut out = [0_u8; Self::BYTE_STRIDE];
        let vals = [
            self.position.x,
            self.position.y,
            self.position.z,
            self.normal.x,
            self.normal.y,
            self.normal.z,
            self.tangent.x,
            self.tangent.y,
            self.tangent.z,
            self.tangent.w,
            self.uv.x,
            self.uv.y,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Adaptive level-of-detail planetary sphere mesh (`LodSphereMesh`).
#[derive(Clone, Debug, PartialEq)]
pub struct LodSphereMesh {
    /// Discrete LOD index (`0..=6`).
    pub lod_level: u8,
    /// Vertex buffer for this sphere or UV tile patch.
    pub vertices: Vec<PlanetVertex>,
    /// Counter-clockwise triangle index buffer.
    pub indices: Vec<u32>,
}

impl LodSphereMesh {
    /// Choose an appropriate tessellation LOD (`0..=6`) for a body with projected
    /// screen radius `disc_radius_pixels`.
    #[must_use]
    pub fn lod_for_pixel_radius(disc_radius_pixels: f32) -> u8 {
        if !disc_radius_pixels.is_finite() || disc_radius_pixels < 6.0 {
            0
        } else if disc_radius_pixels < 18.0 {
            1
        } else if disc_radius_pixels < 50.0 {
            2
        } else if disc_radius_pixels < 140.0 {
            3
        } else if disc_radius_pixels < 400.0 {
            4
        } else if disc_radius_pixels < 1200.0 {
            5
        } else {
            6
        }
    }

    /// Generate a complete triaxial/oblate sphere mesh at `lod_level`.
    ///
    /// `semi_axes` defines the ellipsoid radii `(a, b, c)` where `b` is the polar axis.
    #[must_use]
    pub fn generate_sphere(lod_level: u8, semi_axes: Vec3) -> Self {
        let clamped_lod = lod_level.min(6);
        let lat_segments = 8_u32 << u32::from(clamped_lod.min(4));
        let lon_segments = lat_segments * 2;
        Self::generate_patch(
            clamped_lod,
            semi_axes,
            0.0,
            1.0,
            0.0,
            1.0,
            lon_segments,
            lat_segments,
        )
    }

    /// Generate a spherical quad patch covering equirectangular UV range `[u0, u1] x [v0, v1]`,
    /// used directly for `.ctx` Virtual Texture tile rendering (`US-S8-02`).
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        clippy::cast_precision_loss,
        reason = "explicit UV bounds and segment counts avoid wrapper structs for hot tile generation"
    )]
    pub fn generate_patch(
        lod_level: u8,
        semi_axes: Vec3,
        u0: f32,
        u1: f32,
        v0: f32,
        v1: f32,
        lon_segments: u32,
        lat_segments: u32,
    ) -> Self {
        let cols = lon_segments.max(2);
        let rows = lat_segments.max(2);
        let safe_axes = Vec3::new(
            semi_axes.x.abs().max(1.0e-5),
            semi_axes.y.abs().max(1.0e-5),
            semi_axes.z.abs().max(1.0e-5),
        );
        let inv_axes_sq = Vec3::new(
            1.0 / (safe_axes.x * safe_axes.x),
            1.0 / (safe_axes.y * safe_axes.y),
            1.0 / (safe_axes.z * safe_axes.z),
        );

        let vert_count = ((cols + 1) as usize) * ((rows + 1) as usize);
        let mut vertices = Vec::with_capacity(vert_count);

        for row in 0..=rows {
            let tv = (row as f32) / (rows as f32);
            let v = v0 + (v1 - v0) * tv;
            let theta = v * PI; // 0 = north pole (+Y), PI = south pole (-Y)
            let sin_t = theta.sin();
            let cos_t = theta.cos();

            for col in 0..=cols {
                let tu = (col as f32) / (cols as f32);
                let u = u0 + (u1 - u0) * tu;
                let phi = u * TAU;
                let sin_p = phi.sin();
                let cos_p = phi.cos();

                let unit = Vec3::new(-sin_t * cos_p, cos_t, sin_t * sin_p);
                let position = unit * safe_axes;

                // Outward ellipsoid normal proportional to (x/a^2, y/b^2, z/c^2).
                let raw_normal = position * inv_axes_sq;
                let normal = raw_normal.try_normalize().unwrap_or(unit);

                // Eastward tangent dP/dphi orthogonalized against the ellipsoid normal.
                let east = Vec3::new(sin_p * safe_axes.x, 0.0, cos_p * safe_axes.z);
                let tangent_dir = (east - normal * east.dot(normal))
                    .try_normalize()
                    .unwrap_or(Vec3::X);

                vertices.push(PlanetVertex {
                    position,
                    normal,
                    tangent: Vec4::new(tangent_dir.x, tangent_dir.y, tangent_dir.z, 1.0),
                    uv: Vec2::new(tu, tv),
                });
            }
        }

        let mut indices = Vec::with_capacity((cols as usize) * (rows as usize) * 6);
        let stride = cols + 1;
        for row in 0..rows {
            for col in 0..cols {
                let i0 = row * stride + col;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
            }
        }

        Self {
            lod_level,
            vertices,
            indices,
        }
    }

    /// Pack all vertices into contiguous little-endian GPU bytes.
    #[must_use]
    pub fn pack_vertex_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.vertices.len() * PlanetVertex::BYTE_STRIDE);
        for v in &self.vertices {
            bytes.extend_from_slice(&v.to_bytes());
        }
        bytes
    }

    /// Pack all triangle indices into contiguous little-endian `u32` GPU bytes.
    #[must_use]
    pub fn pack_index_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.indices.len() * 4);
        for &idx in &self.indices {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
        bytes
    }
}

/// Directional stellar light source illuminating a planet or ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSource {
    /// Unit vector pointing from the planet center toward the star.
    pub direction: Vec3,
    /// Linear-light RGB stellar radiance color.
    pub color: Vec3,
    /// Apparent angular radius of the star as seen from the planet (radians).
    pub apparent_radius_rad: f32,
}

impl Default for LightSource {
    fn default() -> Self {
        Self {
            direction: Vec3::X,
            color: Vec3::ONE,
            // Sun apparent angular radius at 1 AU (~0.266 deg).
            apparent_radius_rad: 0.004_65,
        }
    }
}

/// Spherical occluder casting an umbral/penumbral eclipse shadow onto a planet (`FR-034`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EclipseShadow {
    /// Occluder center in the same coordinate frame as the shaded surface point.
    pub occluder_center: Vec3,
    /// Occluder radius in the same units as `occluder_center`.
    pub occluder_radius: f32,
}

/// Compute the eclipse illumination factor in `[0.0, 1.0]` at `surface_pos` from `light`
/// cast by `shadow` (`0.0` = total umbra, `(0, 1)` = penumbra, `1.0` = unoccluded).
#[must_use]
pub fn eclipse_shadow_factor(
    surface_pos: Vec3,
    light: &LightSource,
    shadow: &EclipseShadow,
) -> f32 {
    let to_occluder = shadow.occluder_center - surface_pos;
    let light_dir = light.direction.normalize_or_zero();
    let proj_dist = to_occluder.dot(light_dir);
    // Occluder is behind the surface relative to the light source.
    if proj_dist <= 0.0 {
        return 1.0;
    }

    let perp_sq = (to_occluder.length_squared() - proj_dist * proj_dist).max(0.0);
    let perp_dist = perp_sq.sqrt();
    let star_radius_at_occ = proj_dist * light.apparent_radius_rad.max(0.0);
    let penumbra_radius = shadow.occluder_radius + star_radius_at_occ;
    let umbra_radius = (shadow.occluder_radius - star_radius_at_occ).max(0.0);

    if perp_dist >= penumbra_radius {
        return 1.0;
    }
    if umbra_radius > 0.0 && perp_dist <= umbra_radius {
        return 0.0;
    }

    // Smooth penumbra / annular overlap fraction.
    let span = (penumbra_radius - umbra_radius).max(1.0e-5);
    let t = ((perp_dist - umbra_radius) / span).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);

    // Annular eclipse case: occluder smaller than apparent solar disc never reaches 0.0.
    if shadow.occluder_radius < star_radius_at_occ && star_radius_at_occ > 0.0 {
        let area_ratio = (shadow.occluder_radius / star_radius_at_occ)
            .powi(2)
            .min(1.0);
        let min_illum = 1.0 - area_ratio;
        min_illum + (1.0 - min_illum) * smooth
    } else {
        smooth
    }
}

/// Physical surface material parameters for planetary rendering (`FR-034`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetMaterial {
    /// Linear-light diffuse albedo color.
    pub diffuse_color: Vec3,
    /// Linear-light specular tint (e.g. ocean glint).
    pub specular_color: Vec3,
    /// Blinn-Phong specular exponent.
    pub specular_power: f32,
    /// Lunar-Lambert limb darkening factor (`0.0` = pure Lambert, `1.0` = Lommel-Seeliger).
    pub lunar_lambert: f32,
    /// Ambient fill term for subtle dark-side visibility.
    pub ambient: f32,
    /// Night-side emissive city-light scale.
    pub night_light_strength: f32,
    /// Cloud layer linear albedo color.
    pub cloud_color: Vec3,
    /// Cloud layer opacity (`0.0` disables clouds).
    pub cloud_opacity: f32,
}

impl Default for PlanetMaterial {
    fn default() -> Self {
        Self {
            diffuse_color: Vec3::ONE,
            specular_color: Vec3::splat(0.5),
            specular_power: 32.0,
            lunar_lambert: 0.0,
            ambient: 0.005,
            night_light_strength: 1.0,
            cloud_color: Vec3::ONE,
            cloud_opacity: 0.0,
        }
    }
}

/// Evaluate multi-light planetary surface shading with specular mask, night-side lights,
/// cloud deck blending, eclipse shadows, and optional ring shadow attenuation (`FR-034`).
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "matches the exact per-fragment material, lighting, and shadow inputs of planet.wgsl"
)]
pub fn shade_planet_surface(
    surface_pos: Vec3,
    normal: Vec3,
    view_dir: Vec3,
    albedo_linear: Vec3,
    specular_mask: f32,
    night_lights_linear: Vec3,
    cloud_sample: Vec4,
    material: &PlanetMaterial,
    lights: &[LightSource],
    eclipses: &[EclipseShadow],
    ring_shadow: f32,
) -> Vec3 {
    let n = normal.normalize_or_zero();
    let v = view_dir.normalize_or_zero();
    let n_dot_v = n.dot(v).max(0.0);

    let mut total_diffuse = Vec3::splat(material.ambient);
    let mut total_specular = Vec3::ZERO;
    let mut max_day_factor = 0.0_f32;

    for light in lights {
        let l = light.direction.normalize_or_zero();
        let n_dot_l = n.dot(l).max(0.0);
        if n_dot_l <= 0.0 {
            continue;
        }

        let mut shadow_atten = ring_shadow.clamp(0.0, 1.0);
        for ecl in eclipses.iter().take(MAX_ECLIPSE_SHADOWS) {
            shadow_atten *= eclipse_shadow_factor(surface_pos, light, ecl);
        }

        let ll_term = if material.lunar_lambert > 0.0 {
            let lommel = n_dot_l / (n_dot_l + n_dot_v).max(1.0e-4);
            n_dot_l + (lommel - n_dot_l) * material.lunar_lambert.clamp(0.0, 1.0)
        } else {
            n_dot_l
        };

        total_diffuse += light.color * (ll_term * shadow_atten);
        max_day_factor = max_day_factor.max((n_dot_l * 4.0).clamp(0.0, 1.0));

        if specular_mask > 0.0 {
            let half_vec = (l + v).normalize_or_zero();
            let spec = n
                .dot(half_vec)
                .max(0.0)
                .powf(material.specular_power.max(1.0));
            total_specular += light.color * (spec * specular_mask * shadow_atten);
        }
    }

    let base_surface = albedo_linear * material.diffuse_color * total_diffuse
        + material.specular_color * total_specular;
    // Night-side city lights fade smoothly across the terminator.
    let night_weight = (1.0 - max_day_factor).clamp(0.0, 1.0);
    let lit_surface =
        base_surface + night_lights_linear * (material.night_light_strength * night_weight);

    // Blend animated cloud layer over surface (clouds scatter sunlight, dim night lights beneath).
    let cloud_alpha = (cloud_sample.w * material.cloud_opacity).clamp(0.0, 1.0);
    if cloud_alpha > 0.0 {
        let cloud_lit = cloud_sample.truncate() * material.cloud_color * total_diffuse;
        lit_surface * (1.0 - cloud_alpha) + cloud_lit * cloud_alpha
    } else {
        lit_surface
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_sphere_mesh_builds_valid_ellipsoid_normals_tangents_and_indices() {
        let semi_axes = Vec3::new(6378.137, 6356.752, 6378.137);
        let mesh = LodSphereMesh::generate_sphere(2, semi_axes);
        assert_eq!(mesh.lod_level, 2);
        assert_ne!(mesh.vertices, []);
        assert_eq!(mesh.indices.len() % 3, 0);

        let vcount = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        for &idx in &mesh.indices {
            assert!(idx < vcount);
        }
        for v in &mesh.vertices {
            assert!((v.normal.length() - 1.0).abs() < 1.0e-4);
            let t = v.tangent.truncate();
            assert!((t.length() - 1.0).abs() < 1.0e-4);
            assert!(v.normal.dot(t).abs() < 1.0e-3);
        }

        assert!(
            LodSphereMesh::lod_for_pixel_radius(4.0) < LodSphereMesh::lod_for_pixel_radius(500.0)
        );
        assert_eq!(
            mesh.pack_vertex_bytes().len(),
            mesh.vertices.len() * PlanetVertex::BYTE_STRIDE
        );
    }

    #[test]
    fn eclipse_shadow_transitions_from_umbra_through_penumbra_to_sunlit() {
        let light = LightSource {
            direction: Vec3::X,
            color: Vec3::ONE,
            apparent_radius_rad: 0.004_65,
        };
        // Moon-like occluder 384_400 km toward the Sun, radius 1_737.4 km.
        // Apparent solar radius at Moon distance is ~1787 km; bring Moon slightly closer (356_000 km)
        // for a total solar eclipse (solar cone ~1655 km < 1737.4 km => umbra radius ~82 km).
        let moon = EclipseShadow {
            occluder_center: Vec3::new(356_000.0, 0.0, 0.0),
            occluder_radius: 1737.4,
        };

        let center_umbra = eclipse_shadow_factor(Vec3::ZERO, &light, &moon);
        let mid_penumbra = eclipse_shadow_factor(Vec3::new(0.0, 1500.0, 0.0), &light, &moon);
        let outside = eclipse_shadow_factor(Vec3::new(0.0, 5000.0, 0.0), &light, &moon);
        let behind = eclipse_shadow_factor(Vec3::new(400_000.0, 0.0, 0.0), &light, &moon);

        assert_eq!(center_umbra, 0.0);
        assert!(mid_penumbra > 0.0 && mid_penumbra < 1.0);
        assert_eq!(outside, 1.0);
        assert_eq!(behind, 1.0);
    }

    #[test]
    fn planet_shading_handles_terminator_specular_ocean_night_lights_and_clouds() {
        let light = LightSource {
            direction: Vec3::X,
            color: Vec3::ONE,
            apparent_radius_rad: 0.004_65,
        };
        let mat = PlanetMaterial {
            diffuse_color: Vec3::new(0.2, 0.4, 0.8),
            specular_color: Vec3::splat(0.8),
            specular_power: 32.0,
            night_light_strength: 1.0,
            cloud_opacity: 0.5,
            ..PlanetMaterial::default()
        };

        // Day side with ocean specular glint (normal == light == view == +X).
        let day_ocean = shade_planet_surface(
            Vec3::new(6378.0, 0.0, 0.0),
            Vec3::X,
            Vec3::X,
            Vec3::ONE,
            1.0,
            Vec3::new(1.0, 0.8, 0.4),
            Vec4::new(1.0, 1.0, 1.0, 0.0),
            &mat,
            &[light],
            &[],
            1.0,
        );
        // Night side (-X) shows city lights without daylight.
        let night_city = shade_planet_surface(
            Vec3::new(-6378.0, 0.0, 0.0),
            -Vec3::X,
            -Vec3::X,
            Vec3::ONE,
            0.0,
            Vec3::new(1.0, 0.8, 0.4),
            Vec4::new(1.0, 1.0, 1.0, 0.0),
            &mat,
            &[light],
            &[],
            1.0,
        );
        // Full cloud deck brightens day side toward white.
        let cloudy_day = shade_planet_surface(
            Vec3::new(6378.0, 0.0, 0.0),
            Vec3::X,
            Vec3::X,
            Vec3::ONE,
            0.0,
            Vec3::ZERO,
            Vec4::new(1.0, 1.0, 1.0, 1.0),
            &mat,
            &[light],
            &[],
            1.0,
        );

        assert!(day_ocean.z > 1.0); // diffuse + ocean specular glint
        assert!(night_city.x > 0.9 && night_city.z < 0.5); // warm night lights dominate
        assert!(cloudy_day.x > 0.5); // white clouds lift red channel over blue ocean
    }
}
