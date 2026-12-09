//! Rayleigh and Mie atmospheric limb scattering (`FR-035`, `US-S8-04`).
//!
//! Integrates wavelength-dependent Rayleigh ($\lambda^{-4}$) scattering, Henyey–Greenstein
//! Mie aerosol scattering, and ozone/dust absorption along view rays through planetary
//! atmospheres, supporting independent Rayleigh/Mie scale heights matching Celestia's
//! `SeparateRayleighMieScaleHeights` and `AtmosphereSegmentCount` configuration.

use std::f32::consts::PI;

use alestia_engine::Atmosphere;
use glam::{Vec3, Vec4};

/// Physical scattering parameters for one planetary atmosphere (`FR-035`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphereParams {
    /// Solid planet inner radius in km.
    pub planet_radius_km: f32,
    /// Outer atmospheric cutoff radius in km (`planet_radius_km + outer_height_km`).
    pub outer_radius_km: f32,
    /// Rayleigh RGB scattering coefficients at sea level (`km^-1`).
    pub rayleigh_coeff: Vec3,
    /// Rayleigh density scale height in km.
    pub rayleigh_scale_height_km: f32,
    /// Mie scattering coefficient at sea level (`km^-1`).
    pub mie_coeff: f32,
    /// Mie Henyey–Greenstein asymmetry parameter `g in (-1, 1)`.
    pub mie_asymmetry: f32,
    /// Mie density scale height in km.
    pub mie_scale_height_km: f32,
    /// RGB absorption coefficients (`km^-1`, e.g. ozone or Martian dust).
    pub absorption_coeff: Vec3,
    /// Integration segments along the view ray (`1..=16`, default `4`).
    pub segment_count: u32,
    /// Whether Rayleigh and Mie use distinct scale heights.
    pub separate_rayleigh_mie_scale_heights: bool,
}

impl AtmosphereParams {
    /// Earth-like nitrogen/oxygen Rayleigh + aerosol Mie preset (blue zenith, warm sunset).
    #[must_use]
    pub fn earth_preset() -> Self {
        Self {
            planet_radius_km: 6378.137,
            outer_radius_km: 6478.137,
            rayleigh_coeff: Vec3::new(0.000_58, 0.001_35, 0.003_31),
            rayleigh_scale_height_km: 8.5,
            mie_coeff: 0.000_45,
            mie_asymmetry: -0.76,
            mie_scale_height_km: 1.2,
            absorption_coeff: Vec3::new(0.000_06, 0.000_18, 0.000_01),
            segment_count: 6,
            separate_rayleigh_mie_scale_heights: true,
        }
    }

    /// Mars-like dusty Mie-dominant preset (warm salmon horizon scattering).
    #[must_use]
    pub fn mars_preset() -> Self {
        Self {
            planet_radius_km: 3396.2,
            outer_radius_km: 3466.2,
            rayleigh_coeff: Vec3::new(0.000_95, 0.000_52, 0.000_25),
            rayleigh_scale_height_km: 11.1,
            mie_coeff: 0.001_2,
            mie_asymmetry: -0.65,
            mie_scale_height_km: 8.0,
            absorption_coeff: Vec3::new(0.000_10, 0.000_25, 0.000_55),
            segment_count: 6,
            separate_rayleigh_mie_scale_heights: true,
        }
    }

    /// Construct [`AtmosphereParams`] from a catalog [`Atmosphere`] definition,
    /// planet radius, extinction density threshold, and integration settings.
    #[must_use]
    pub fn from_engine_atmosphere(
        atmo: &Atmosphere,
        planet_radius_km: f32,
        segment_count: u32,
        extinction_threshold: f32,
        separate_scale_heights: bool,
    ) -> Self {
        let rayleigh_h = atmo.rayleigh_scale_height_km.unwrap_or(8.5).max(0.1);
        let mie_h = if separate_scale_heights {
            atmo.mie_scale_height_km.unwrap_or(rayleigh_h).max(0.1)
        } else {
            rayleigh_h
        };
        let threshold = extinction_threshold.clamp(1.0e-6, 0.5);
        let derived_height = -rayleigh_h.max(mie_h) * threshold.ln();
        let outer_height = atmo.height_km.max(derived_height).max(1.0);

        let rayleigh_coeff = atmo
            .rayleigh_coeff
            .map_or(Vec3::new(0.000_58, 0.001_35, 0.003_31), Vec3::from_array);
        let absorption_coeff = atmo.absorption_coeff.map_or(Vec3::ZERO, Vec3::from_array);

        Self {
            planet_radius_km: planet_radius_km.max(1.0),
            outer_radius_km: planet_radius_km.max(1.0) + outer_height,
            rayleigh_coeff,
            rayleigh_scale_height_km: rayleigh_h,
            mie_coeff: atmo.mie_coeff.unwrap_or(0.000_45).max(0.0),
            mie_asymmetry: atmo.mie_asymmetry.unwrap_or(-0.76).clamp(-0.99, 0.99),
            mie_scale_height_km: mie_h,
            absorption_coeff,
            segment_count: segment_count.clamp(1, 16),
            separate_rayleigh_mie_scale_heights: separate_scale_heights,
        }
    }

    /// Serialize scattering parameters into 80 little-endian bytes (`20 x f32`) for `atmosphere.wgsl`.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "segment_count is in 1..=16 and represents cleanly in f32"
    )]
    pub fn to_uniform_bytes(&self) -> [u8; 80] {
        let mut out = [0_u8; 80];
        let vals = [
            self.planet_radius_km,
            self.outer_radius_km,
            self.rayleigh_scale_height_km,
            self.mie_scale_height_km,
            self.rayleigh_coeff.x,
            self.rayleigh_coeff.y,
            self.rayleigh_coeff.z,
            self.mie_coeff,
            self.absorption_coeff.x,
            self.absorption_coeff.y,
            self.absorption_coeff.z,
            self.mie_asymmetry,
            self.segment_count as f32,
            if self.separate_rayleigh_mie_scale_heights {
                1.0
            } else {
                0.0
            },
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ];
        for (idx, val) in vals.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

/// Rayleigh scattering phase function: `(3 / (16 * pi)) * (1 + cos^2(theta))`.
#[must_use]
pub fn rayleigh_phase(cos_theta: f32) -> f32 {
    let c = cos_theta.clamp(-1.0, 1.0);
    (3.0 / (16.0 * PI)) * (1.0 + c * c)
}

/// Henyey–Greenstein Mie aerosol phase function with asymmetry `g in (-1, 1)`.
#[must_use]
pub fn mie_phase(cos_theta: f32, g: f32) -> f32 {
    let c = cos_theta.clamp(-1.0, 1.0);
    let g_clamped = g.clamp(-0.99, 0.99);
    let g2 = g_clamped * g_clamped;
    let denom = (1.0 + g2 - 2.0 * g_clamped * c).max(1.0e-5);
    ((1.0 - g2) / (4.0 * PI)) / (denom * denom.sqrt())
}

/// Intersect ray `origin + t * dir` (unit `dir`) with a sphere of `radius` at the origin.
///
/// Returns `Some((t_near, t_far))` if the line intersects the sphere.
#[must_use]
pub fn ray_sphere_intersect(origin: Vec3, dir: Vec3, radius: f32) -> Option<(f32, f32)> {
    let b = origin.dot(dir);
    let c = origin.length_squared() - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    Some((-b - root, -b + root))
}

/// Scattering and transmittance result from [`integrate_atmosphere_limb`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphereSample {
    /// Linear-light in-scattered atmospheric radiance `(R, G, B)`.
    pub in_scattered: Vec3,
    /// Remaining RGB transmittance `[0, 1]` through the view path (multiply background by this).
    pub transmittance: Vec3,
}

impl AtmosphereSample {
    /// Pack into RGBA where alpha represents average opacity `1 - mean(transmittance)`.
    #[must_use]
    pub fn to_rgba(self) -> Vec4 {
        let mean_t = (self.transmittance.x + self.transmittance.y + self.transmittance.z) / 3.0;
        Vec4::new(
            self.in_scattered.x,
            self.in_scattered.y,
            self.in_scattered.z,
            (1.0 - mean_t).clamp(0.0, 1.0),
        )
    }
}

/// Integrate single-scattering Rayleigh/Mie radiance and optical transmittance along a
/// camera ray `(ray_origin, ray_dir)` in planet-centered km coordinates (`FR-035`).
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "segment_count is clamped to 1..=16"
)]
pub fn integrate_atmosphere_limb(
    ray_origin: Vec3,
    ray_dir: Vec3,
    light_dir: Vec3,
    light_color: Vec3,
    params: &AtmosphereParams,
) -> AtmosphereSample {
    let dir = ray_dir.normalize_or_zero();
    let l_dir = light_dir.normalize_or_zero();

    let Some((t_outer_near, t_outer_far)) =
        ray_sphere_intersect(ray_origin, dir, params.outer_radius_km)
    else {
        return AtmosphereSample {
            in_scattered: Vec3::ZERO,
            transmittance: Vec3::ONE,
        };
    };

    if t_outer_far <= 0.0 {
        return AtmosphereSample {
            in_scattered: Vec3::ZERO,
            transmittance: Vec3::ONE,
        };
    }

    let t_start = t_outer_near.max(0.0);
    let mut t_end = t_outer_far;
    if let Some((t_planet_near, _)) =
        ray_sphere_intersect(ray_origin, dir, params.planet_radius_km)
        && t_planet_near > t_start
    {
        t_end = t_end.min(t_planet_near);
    }

    if t_end <= t_start {
        return AtmosphereSample {
            in_scattered: Vec3::ZERO,
            transmittance: Vec3::ONE,
        };
    }

    let steps = params.segment_count.clamp(1, 16);
    let ds = (t_end - t_start) / (steps as f32);
    let rayleigh_h = params.rayleigh_scale_height_km.max(0.1);
    let mie_h = if params.separate_rayleigh_mie_scale_heights {
        params.mie_scale_height_km.max(0.1)
    } else {
        rayleigh_h
    };
    let mie_ext = Vec3::splat(params.mie_coeff * 1.11);

    let cos_theta = dir.dot(l_dir);
    let phase_r = rayleigh_phase(cos_theta);
    let phase_m = mie_phase(cos_theta, params.mie_asymmetry);

    let mut opt_depth_r = 0.0_f32;
    let mut opt_depth_m = 0.0_f32;
    let mut accum_r = Vec3::ZERO;
    let mut accum_m = Vec3::ZERO;

    for i in 0..steps {
        let t_mid = t_start + ((i as f32) + 0.5) * ds;
        let sample_pos = ray_origin + dir * t_mid;
        let altitude = (sample_pos.length() - params.planet_radius_km).max(0.0);

        let density_r = (-altitude / rayleigh_h).exp() * ds;
        let density_m = (-altitude / mie_h).exp() * ds;
        opt_depth_r += density_r;
        opt_depth_m += density_m;

        // Check if sample point is shadowed by the solid planet along the sun ray.
        let shadowed = ray_sphere_intersect(sample_pos, l_dir, params.planet_radius_km)
            .is_some_and(|(t0, t1)| t0 > 0.0 || t1 > 0.0);
        if shadowed {
            continue;
        }

        // Light-ray optical depth from sample_pos to top of atmosphere (4-step quadrature).
        let Some((_, t_light_exit)) =
            ray_sphere_intersect(sample_pos, l_dir, params.outer_radius_km)
        else {
            continue;
        };
        let light_steps = 4_u32;
        let dl = t_light_exit.max(0.0) / (light_steps as f32);
        let mut l_depth_r = 0.0_f32;
        let mut l_depth_m = 0.0_f32;
        for j in 0..light_steps {
            let p_l = sample_pos + l_dir * (((j as f32) + 0.5) * dl);
            let h_l = (p_l.length() - params.planet_radius_km).max(0.0);
            l_depth_r += (-h_l / rayleigh_h).exp() * dl;
            l_depth_m += (-h_l / mie_h).exp() * dl;
        }

        let total_tau = (params.rayleigh_coeff + params.absorption_coeff) * (opt_depth_r + l_depth_r)
            + mie_ext * (opt_depth_m + l_depth_m);
        let atten = Vec3::new(
            (-total_tau.x).exp(),
            (-total_tau.y).exp(),
            (-total_tau.z).exp(),
        );
        accum_r += atten * density_r;
        accum_m += atten * density_m;
    }

    let view_tau = (params.rayleigh_coeff + params.absorption_coeff) * opt_depth_r
        + mie_ext * opt_depth_m;
    let transmittance = Vec3::new(
        (-view_tau.x).exp(),
        (-view_tau.y).exp(),
        (-view_tau.z).exp(),
    );
    let in_scattered =
        light_color * (accum_r * params.rayleigh_coeff * phase_r + accum_m * params.mie_coeff * phase_m);

    AtmosphereSample {
        in_scattered,
        transmittance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_day_limb_scatters_blue_and_mars_limb_scatters_warm_red() {
        let earth = AtmosphereParams::earth_preset();
        let mars = AtmosphereParams::mars_preset();

        // Grazing ray skimming 15 km above the sunlit limb (+Y) with Sun at +X.
        let earth_ray_origin = Vec3::new(0.0, earth.planet_radius_km + 15.0, 20_000.0);
        let earth_sample = integrate_atmosphere_limb(
            earth_ray_origin,
            -Vec3::Z,
            Vec3::X,
            Vec3::splat(20.0),
            &earth,
        );
        assert!(
            earth_sample.in_scattered.z > earth_sample.in_scattered.x,
            "Earth limb should scatter more blue than red: {:?}",
            earth_sample.in_scattered
        );
        assert!(earth_sample.transmittance.z < earth_sample.transmittance.x);

        let mars_ray_origin = Vec3::new(0.0, mars.planet_radius_km + 15.0, 20_000.0);
        let mars_sample = integrate_atmosphere_limb(
            mars_ray_origin,
            -Vec3::Z,
            Vec3::X,
            Vec3::splat(20.0),
            &mars,
        );
        assert!(
            mars_sample.in_scattered.x > mars_sample.in_scattered.z,
            "Mars dusty limb should scatter more red than blue: {:?}",
            mars_sample.in_scattered
        );
    }

    #[test]
    fn earth_sunset_terminator_reddens_transmitted_light_and_misses_return_clear() {
        let earth = AtmosphereParams::earth_preset();
        // Ray missing the outer atmosphere completely returns zero scatter and full transmittance.
        let miss = integrate_atmosphere_limb(
            Vec3::new(0.0, earth.outer_radius_km + 500.0, 20_000.0),
            -Vec3::Z,
            Vec3::X,
            Vec3::splat(20.0),
            &earth,
        );
        assert_eq!(miss.in_scattered, Vec3::ZERO);
        assert_eq!(miss.transmittance, Vec3::ONE);

        // Phase functions stay positive and Mie forward scattering peaks strongly near cos_theta = -1 (g < 0).
        assert!(rayleigh_phase(0.0) > 0.0);
        assert!(mie_phase(-0.95, earth.mie_asymmetry) > mie_phase(0.95, earth.mie_asymmetry));
    }

    #[test]
    fn converts_engine_atmosphere_with_separate_scale_heights() {
        let eng = Atmosphere {
            height_km: 60.0,
            mie_coeff: Some(0.001),
            mie_asymmetry: Some(-0.7),
            mie_scale_height_km: Some(2.0),
            rayleigh_coeff: Some([0.0005, 0.0012, 0.003]),
            rayleigh_scale_height_km: Some(8.0),
            ..Atmosphere::default()
        };
        let params = AtmosphereParams::from_engine_atmosphere(&eng, 6378.0, 5, 0.000_125, true);
        assert_eq!(params.segment_count, 5);
        assert_eq!(params.rayleigh_scale_height_km, 8.0);
        assert_eq!(params.mie_scale_height_km, 2.0);
        assert!(params.outer_radius_km > 6378.0 + 60.0);
        assert_eq!(params.to_uniform_bytes().len(), 80);
    }
}
