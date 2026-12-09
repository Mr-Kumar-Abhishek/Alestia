//! High-precision 3D universal coordinates (`R128` 64.64 fixed-point micro-light-years) (`FR-026`).
//!
//! Provides sub-millimeter precision near spacecraft while remaining jitter-free across
//! intergalactic distances (`±9.2e12` light-years).

use alestia_astro::{
    au_to_micro_light_years, kilometers_to_micro_light_years, micro_light_years_to_au,
    micro_light_years_to_kilometers,
};
use alestia_math::DVec3;
use alestia_util::R128;

/// Micro-light-years per light-year.
pub const MICRO_LY_PER_LY: f64 = 1.0e6;

/// 3D position stored in `R128` (64.64 signed fixed-point) micro-light-years.
///
/// Mirrors Celestia's `UniversalCoord` (`src/celengine/univcoord.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UniversalCoord {
    /// X coordinate in micro-light-years (`R128`).
    pub x: R128,
    /// Y coordinate in micro-light-years (`R128`).
    pub y: R128,
    /// Z coordinate in micro-light-years (`R128`).
    pub z: R128,
}

impl UniversalCoord {
    /// Origin `(0, 0, 0)` at the Solar System Barycenter.
    pub const ZERO: Self = Self {
        x: R128::ZERO,
        y: R128::ZERO,
        z: R128::ZERO,
    };

    /// Construct directly from three [`R128`] micro-light-year components.
    #[must_use]
    pub const fn new(x: R128, y: R128, z: R128) -> Self {
        Self { x, y, z }
    }

    /// Construct from micro-light-years (`f64`).
    #[must_use]
    pub fn from_micro_ly(v: DVec3) -> Self {
        Self {
            x: R128::from_f64(v.x),
            y: R128::from_f64(v.y),
            z: R128::from_f64(v.z),
        }
    }

    /// Construct from light-years (`f64`).
    #[must_use]
    pub fn from_ly(v: DVec3) -> Self {
        Self::from_micro_ly(v * MICRO_LY_PER_LY)
    }

    /// Construct from Astronomical Units (`f64`).
    #[must_use]
    pub fn from_au(v: DVec3) -> Self {
        Self {
            x: R128::from_f64(au_to_micro_light_years(v.x)),
            y: R128::from_f64(au_to_micro_light_years(v.y)),
            z: R128::from_f64(au_to_micro_light_years(v.z)),
        }
    }

    /// Construct from kilometers (`f64`).
    #[must_use]
    pub fn from_km(v: DVec3) -> Self {
        Self {
            x: R128::from_f64(kilometers_to_micro_light_years(v.x)),
            y: R128::from_f64(kilometers_to_micro_light_years(v.y)),
            z: R128::from_f64(kilometers_to_micro_light_years(v.z)),
        }
    }

    /// Convert to an approximate `DVec3` in light-years.
    #[must_use]
    pub fn to_ly(self) -> DVec3 {
        DVec3::new(self.x.to_f64(), self.y.to_f64(), self.z.to_f64()) / MICRO_LY_PER_LY
    }

    /// Return `self + delta` in kilometers without losing fixed-point precision.
    #[must_use]
    pub fn offset_km(self, delta_km: DVec3) -> Self {
        let d = Self::from_km(delta_km);
        self.saturating_add(d)
    }

    /// Return `self + delta` in light-years.
    #[must_use]
    pub fn offset_ly(self, delta_ly: DVec3) -> Self {
        let d = Self::from_ly(delta_ly);
        self.saturating_add(d)
    }

    /// Exact vector `(self - origin)` expressed in micro-light-years (`DVec3`).
    #[must_use]
    pub fn offset_from_micro_ly(self, origin: Self) -> DVec3 {
        let dx = self.x.checked_sub(origin.x).unwrap_or(R128::ZERO).to_f64();
        let dy = self.y.checked_sub(origin.y).unwrap_or(R128::ZERO).to_f64();
        let dz = self.z.checked_sub(origin.z).unwrap_or(R128::ZERO).to_f64();
        DVec3::new(dx, dy, dz)
    }

    /// Exact vector `(self - origin)` expressed in kilometers (`DVec3`).
    #[must_use]
    pub fn offset_from_km(self, origin: Self) -> DVec3 {
        let mly = self.offset_from_micro_ly(origin);
        DVec3::new(
            micro_light_years_to_kilometers(mly.x),
            micro_light_years_to_kilometers(mly.y),
            micro_light_years_to_kilometers(mly.z),
        )
    }

    /// Exact vector `(self - origin)` expressed in Astronomical Units (`DVec3`).
    #[must_use]
    pub fn offset_from_au(self, origin: Self) -> DVec3 {
        let mly = self.offset_from_micro_ly(origin);
        DVec3::new(
            micro_light_years_to_au(mly.x),
            micro_light_years_to_au(mly.y),
            micro_light_years_to_au(mly.z),
        )
    }

    /// Exact vector `(self - origin)` expressed in light-years (`DVec3`).
    #[must_use]
    pub fn offset_from_ly(self, origin: Self) -> DVec3 {
        self.offset_from_micro_ly(origin) / MICRO_LY_PER_LY
    }

    /// Euclidean distance between `self` and `other` in kilometers.
    #[must_use]
    pub fn distance_km(self, other: Self) -> f64 {
        self.offset_from_km(other).length()
    }

    /// Euclidean distance between `self` and `other` in light-years.
    #[must_use]
    pub fn distance_ly(self, other: Self) -> f64 {
        self.offset_from_ly(other).length()
    }

    /// Component-wise addition, clamping on overflow instead of panicking.
    #[must_use]
    pub fn saturating_add(self, rhs: Self) -> Self {
        Self {
            x: self.x.checked_add(rhs.x).unwrap_or(R128::MAX),
            y: self.y.checked_add(rhs.y).unwrap_or(R128::MAX),
            z: self.z.checked_add(rhs.z).unwrap_or(R128::MAX),
        }
    }

    /// Linearly interpolate between `self` and `target` at parameter `t in [0, 1]`.
    #[must_use]
    pub fn lerp(self, target: Self, t: f64) -> Self {
        let delta_mly = target.offset_from_micro_ly(self) * t.clamp(0.0, 1.0);
        self.saturating_add(Self::from_micro_ly(delta_mly))
    }

    /// Encode `(x, y, z)` as Celestia Base64 `cel://` query strings.
    #[must_use]
    pub fn encode_base64(self) -> [String; 3] {
        [
            self.x.encode_base64(),
            self.y.encode_base64(),
            self.z.encode_base64(),
        ]
    }

    /// Decode `(x, y, z)` from Celestia Base64 `cel://` query strings.
    #[must_use]
    pub fn decode_base64(x: &str, y: &str, z: &str) -> Option<Self> {
        Some(Self {
            x: R128::decode_base64(x)?,
            y: R128::decode_base64(y)?,
            z: R128::decode_base64(z)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_sub_millimeter_precision_at_galactic_distances() -> Result<(), String> {
        // Place a spacecraft 100,000 light-years away, then displace by 0.5 millimeters (5e-7 km)
        let galactic_base = UniversalCoord::from_ly(DVec3::new(100_000.0, -42_000.0, 12_345.0));
        let delta_km = DVec3::new(5.0e-7, -2.5e-7, 1.0e-7);
        let displaced = galactic_base.offset_km(delta_km);
        let recovered = displaced.offset_from_km(galactic_base);

        // Error must remain strictly below 1e-9 km (1 micrometer)
        assert!(
            (recovered - delta_km).length() < 1.0e-9,
            "recovered={recovered:?}, expected={delta_km:?}"
        );

        // Base64 roundtrip
        let [bx, by, bz] = displaced.encode_base64();
        let decoded = UniversalCoord::decode_base64(&bx, &by, &bz).ok_or("decode failed")?;
        assert_eq!(decoded, displaced);
        Ok(())
    }
}
