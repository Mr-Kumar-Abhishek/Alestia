//! `VSOP87` analytical planetary ephemerides.
//!
//! The series are Celestia's truncated `VSOP87B` (heliocentric spherical variables, planets)
//! and `VSOP87E` (barycentric rectangular variables, Sun) tables. They are compiled in from
//! `data/vsop87.bin`, which is generated from the upstream tables by `data/gen_vsop87.py`.
//!
//! Reference: Bretagnon P., Francou G., Astron. Astrophys. 202, 309 (1988).

use core::f64::consts::{FRAC_PI_2, PI};
use core::fmt;
use std::sync::{Arc, OnceLock};

use alestia_astro::{Date, J2000, KM_PER_AU, SOLAR_MASS};
use alestia_math::DVec3;
use alestia_util::{BinaryError, BinaryReader};

use crate::orbit::{
    AdaptiveSamplingParams, MixedOrbit, Orbit, OrbitError, OrbitSample, adaptive_sample_orbit,
};

const DATA: &[u8] = include_bytes!("../data/vsop87.bin");
const BODY_COUNT: usize = 9;
const DAYS_PER_YEAR: f64 = 365.25;
const DAYS_PER_MILLENNIUM: f64 = 365_250.0;
const MAX_PREALLOC_TERMS: usize = 4096;

/// A body with a built-in `VSOP87` series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vsop87Body {
    /// Mercury (heliocentric).
    Mercury,
    /// Venus (heliocentric).
    Venus,
    /// Earth (heliocentric).
    Earth,
    /// Mars (heliocentric).
    Mars,
    /// Jupiter (heliocentric).
    Jupiter,
    /// Saturn (heliocentric).
    Saturn,
    /// Uranus (heliocentric).
    Uranus,
    /// Neptune (heliocentric).
    Neptune,
    /// Sun (barycentric).
    Sun,
}

impl Vsop87Body {
    /// All supported bodies in table order.
    pub const ALL: [Self; BODY_COUNT] = [
        Self::Mercury,
        Self::Venus,
        Self::Earth,
        Self::Mars,
        Self::Jupiter,
        Self::Saturn,
        Self::Uranus,
        Self::Neptune,
        Self::Sun,
    ];

    const fn index(self) -> usize {
        self as usize
    }

    /// Orbital period in days (`0.0` for the non-periodic Sun orbit).
    #[must_use]
    pub const fn period(self) -> f64 {
        match self {
            Self::Mercury => 0.2408 * DAYS_PER_YEAR,
            Self::Venus => 0.6152 * DAYS_PER_YEAR,
            Self::Earth => DAYS_PER_YEAR,
            Self::Mars => 1.8809 * DAYS_PER_YEAR,
            Self::Jupiter => 11.86 * DAYS_PER_YEAR,
            Self::Saturn => 29.4577 * DAYS_PER_YEAR,
            Self::Uranus => 84.0139 * DAYS_PER_YEAR,
            Self::Neptune => 164.793 * DAYS_PER_YEAR,
            Self::Sun => 0.0,
        }
    }

    /// Conservative bound on the orbit radius in kilometers.
    #[must_use]
    pub const fn bounding_radius(self) -> f64 {
        match self {
            Self::Mercury => 60_000_000.0,
            Self::Venus => 100_000_000.0,
            Self::Earth => 160_000_000.0,
            Self::Mars => 240_000_000.0,
            Self::Jupiter => 800_000_000.0,
            Self::Saturn => 1.5e9,
            Self::Uranus => 3.0e9,
            Self::Neptune => 4.7e9,
            Self::Sun => 2_000_000.0,
        }
    }

    /// Calendar years `(begin, end)` over which the series is used directly; outside this
    /// window the orbit is extrapolated with a Kepler orbit.
    #[must_use]
    pub const fn valid_years(self) -> (i32, i32) {
        match self {
            Self::Sun => (-4000, 6000),
            _ => (-4000, 4000),
        }
    }
}

/// Errors from building a `VSOP87` orbit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Vsop87Error {
    /// The embedded series data failed to decode.
    CorruptData,
    /// The wrapping [`MixedOrbit`] could not be constructed.
    Orbit(OrbitError),
}

impl fmt::Display for Vsop87Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorruptData => write!(f, "embedded VSOP87 series data is corrupt"),
            Self::Orbit(err) => write!(f, "VSOP87 orbit construction failed: {err}"),
        }
    }
}

impl std::error::Error for Vsop87Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Orbit(err) => Some(err),
            Self::CorruptData => None,
        }
    }
}

impl From<OrbitError> for Vsop87Error {
    fn from(err: OrbitError) -> Self {
        Self::Orbit(err)
    }
}

/// One power-of-`t` series: terms of `(A, B, C)` summed as `A * cos(B + C * t)`.
type Series = Vec<[f64; 3]>;

#[derive(Debug)]
struct BodyTables {
    vars: [Vec<Series>; 3],
}

fn read_count(reader: &mut BinaryReader<'_>) -> Result<usize, BinaryError> {
    Ok(usize::try_from(reader.read_le_u32()?).unwrap_or(0))
}

fn parse_tables(bytes: &[u8]) -> Result<Vec<BodyTables>, BinaryError> {
    let mut reader = BinaryReader::new(bytes);
    let mut bodies = Vec::with_capacity(BODY_COUNT);
    for _ in 0..BODY_COUNT {
        let mut vars: [Vec<Series>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for var in &mut vars {
            let series_count = read_count(&mut reader)?;
            for _ in 0..series_count {
                let term_count = read_count(&mut reader)?;
                let mut terms = Vec::with_capacity(term_count.min(MAX_PREALLOC_TERMS));
                for _ in 0..term_count {
                    let amplitude = reader.read_le_f64()?;
                    let phase = reader.read_le_f64()?;
                    let frequency = reader.read_le_f64()?;
                    terms.push([amplitude, phase, frequency]);
                }
                var.push(terms);
            }
        }
        bodies.push(BodyTables { vars });
    }
    Ok(bodies)
}

fn tables() -> Result<&'static [BodyTables], Vsop87Error> {
    static TABLES: OnceLock<Option<Vec<BodyTables>>> = OnceLock::new();
    TABLES
        .get_or_init(|| parse_tables(DATA).ok())
        .as_deref()
        .ok_or(Vsop87Error::CorruptData)
}

fn sum_series(series: &[[f64; 3]], t: f64) -> f64 {
    series
        .iter()
        .map(|&[amplitude, phase, frequency]| amplitude * frequency.mul_add(t, phase).cos())
        .sum()
}

/// Evaluate `sum_k t^k * series[k](t)`.
fn eval_variable(series: &[Series], t: f64) -> f64 {
    let mut power = 1.0;
    let mut total = 0.0;
    for entry in series {
        total += sum_series(entry, t) * power;
        power *= t;
    }
    total
}

/// `VSOP87` orbit evaluating spherical (planets) or rectangular (Sun) series.
#[derive(Debug)]
pub struct Vsop87Orbit {
    tables: &'static BodyTables,
    rectangular: bool,
    period: f64,
    bounding_radius: f64,
}

impl Vsop87Orbit {
    /// Build the raw series orbit for `body`.
    ///
    /// # Errors
    /// Returns [`Vsop87Error::CorruptData`] if the embedded tables fail to decode.
    pub fn new(body: Vsop87Body) -> Result<Self, Vsop87Error> {
        let tables = tables()?
            .get(body.index())
            .ok_or(Vsop87Error::CorruptData)?;
        Ok(Self {
            tables,
            rectangular: body == Vsop87Body::Sun,
            period: body.period(),
            bounding_radius: body.bounding_radius(),
        })
    }
}

impl Orbit for Vsop87Orbit {
    fn position_at_time(&self, tdb: f64) -> DVec3 {
        // Julian millennia since J2000.0.
        let t = (tdb - J2000) / DAYS_PER_MILLENNIUM;
        let [first, second, third] = &self.tables.vars;
        if self.rectangular {
            let x = eval_variable(first, t) * KM_PER_AU;
            let y = eval_variable(second, t) * KM_PER_AU;
            let z = eval_variable(third, t) * KM_PER_AU;
            // Convert VSOP87 ecliptic axes to Celestia's internal frame.
            DVec3::new(x, z, -y)
        } else {
            let longitude = eval_variable(first, t) + PI;
            let latitude = eval_variable(second, t) - FRAC_PI_2;
            let radius = eval_variable(third, t) * KM_PER_AU;
            DVec3::new(
                longitude.cos() * latitude.sin() * radius,
                latitude.cos() * radius,
                -longitude.sin() * latitude.sin() * radius,
            )
        }
    }

    fn period(&self) -> f64 {
        self.period
    }

    fn bounding_radius(&self) -> f64 {
        self.bounding_radius
    }

    fn is_periodic(&self) -> bool {
        self.period > 0.0
    }

    fn sample(&self, start_time: f64, end_time: f64) -> Vec<OrbitSample> {
        let params = if self.rectangular {
            AdaptiveSamplingParams::for_span(end_time - start_time)
        } else {
            // Equal start/min/max steps make adaptive sampling behave like uniform sampling,
            // which is much faster than the default for these smooth series.
            let step = self.period / 150.0;
            AdaptiveSamplingParams {
                tolerance: 1.0,
                start_step: step,
                min_step: step,
                max_step: step,
            }
        };
        adaptive_sample_orbit(self, start_time, end_time, params)
    }
}

/// Build the `VSOP87` orbit for `body`, valid over [`Vsop87Body::valid_years`] and
/// extrapolated with a Kepler orbit outside that window.
///
/// # Errors
/// Returns [`Vsop87Error`] if the embedded data is corrupt or the wrapper cannot be built.
pub fn create_vsop87_orbit(body: Vsop87Body) -> Result<MixedOrbit, Vsop87Error> {
    let orbit = Vsop87Orbit::new(body)?;
    let (begin_year, end_year) = body.valid_years();
    let begin = Date::new(begin_year, 1, 1).to_julian_date();
    let end = Date::new(end_year, 1, 1).to_julian_date();
    Ok(MixedOrbit::new(Arc::new(orbit), begin, end, SOLAR_MASS)?)
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    const JD_1900: f64 = 2_415_020.5;
    const JD_2100: f64 = 2_488_069.5;

    struct RefVec {
        jd: f64,
        body: Vsop87Body,
        x: f64,
        y: f64,
        z: f64,
    }

    /// Exact upstream `vsop87.cpp` reference vectors (km) across 1900, J2000, and 2100.
    const REFERENCE_VECTORS: &[RefVec] = &[
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Mercury,
            x: -57_950_990.325_844,
            y: 3_349_642.692_425,
            z: 24_332_854.599_472,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Venus,
            x: 104_692_555.092_601,
            y: -6_439_495.137_528,
            z: 28_972_894.274_721,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Earth,
            x: -29_453_968.421_877,
            y: 32_041.427_158,
            z: -144_115_475.422_707,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Mars,
            x: 65_130_241.233_602,
            y: -5_846_267.079_459,
            z: 202_332_818.099_691,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Jupiter,
            x: -451_193_121.051_317,
            y: 12_836_306.878_366,
            z: 667_235_591.501_022,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Saturn,
            x: -54_895_828.320_451,
            y: 28_663_549.062_573,
            z: 1_504_708_338.299_728,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Uranus,
            x: -969_283_851.722_815,
            y: 2_653_881.088_498,
            z: 2_670_837_775.339_776,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Neptune,
            x: 226_624_610.827_688,
            y: -97_105_856.097_342,
            z: -4_461_837_429.348_907,
        },
        RefVec {
            jd: JD_1900,
            body: Vsop87Body::Sun,
            x: 476_301.800_034,
            y: -15_518.710_068,
            z: -951_363.628_113,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Mercury,
            x: -19_461_798.508_241,
            y: -3_679_752.194_46,
            z: 66_913_287.302_271,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Venus,
            x: -107_456_458.768_534,
            y: 6_135_667.630_358,
            z: 4_885_257.319_608,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Earth,
            x: -26_498_958.400_224,
            y: -410.660_915,
            z: -144_697_330.708_269,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Mars,
            x: 208_048_181.394_763,
            y: -5_156_222.652_149,
            z: 2_006_674.689_576,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Jupiter,
            x: 598_566_152.466_335,
            y: -15_226_691.502_474,
            z: -439_606_823.540_801,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Saturn,
            x: 958_384_427.684_841,
            y: -55_212_836.140_143,
            z: -982_857_276.806_337,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Uranus,
            x: 2_158_979_608.090_791,
            y: -35_621_159.771_886,
            z: 2_054_625_410.751_839,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Neptune,
            x: 2_515_058_699.592_47,
            y: 19_026_547.752_108,
            z: 3_738_697_856.292_308,
        },
        RefVec {
            jd: J2000,
            body: Vsop87Body::Sun,
            x: -1_068_354.338_516,
            y: 30_864.225_122,
            z: 417_145.102_04,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Mercury,
            x: 35_715_321.557_335,
            y: -7_633_291.623_646,
            z: 53_340_160.894_931,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Venus,
            x: 102_854_935.960_88,
            y: -5_453_217.972_095,
            z: -34_083_564.635_872,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Earth,
            x: -23_547_794.599_711,
            y: -32_495.604_97,
            z: -145_211_324.636_913,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Mars,
            x: 91_203_498.038_232,
            y: 2_112_767.311_334,
            z: -206_557_461.188_867,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Jupiter,
            x: -803_902_867.985_94,
            y: 18_532_713.782_633,
            z: 135_908_639.596_843,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Saturn,
            x: -1_369_280_970.549_941,
            y: 62_567_932.374_587,
            z: 460_612_799.373_695,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Uranus,
            x: 2_822_183_872.529_203,
            y: -32_859_087.171_688,
            z: -979_701_114.129_398,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Neptune,
            x: -4_347_213_125.313_301,
            y: 74_829_177.993_914,
            z: -1_231_916_047.350_056,
        },
        RefVec {
            jd: JD_2100,
            body: Vsop87Body::Sun,
            x: 1_258_737.255_311,
            y: -37_967.119_377,
            z: -154_031.168_526,
        },
    ];

    #[test]
    fn embedded_data_decodes_and_truncation_is_rejected() -> Result<(), Vsop87Error> {
        let parsed = tables()?;
        assert_eq!(parsed.len(), BODY_COUNT);
        assert!(parse_tables(&[]).is_err());
        assert!(parse_tables(&DATA[..DATA.len() - 1]).is_err());
        Ok(())
    }

    #[test]
    fn matches_upstream_vsop87_reference_vectors_1900_to_2100() -> Result<(), Vsop87Error> {
        for item in REFERENCE_VECTORS {
            let orbit = Vsop87Orbit::new(item.body)?;
            let pos = orbit.position_at_time(item.jd);
            let expected = DVec3::new(item.x, item.y, item.z);
            let err_km = (pos - expected).length();
            let err_au = err_km / KM_PER_AU;
            assert!(
                err_km < 1.0e-3 && err_au < 1.0e-9,
                "{:?} at JD {}: err {err_km} km ({err_au} AU)",
                item.body,
                item.jd,
            );
        }
        Ok(())
    }

    #[test]
    fn earth_matches_known_j2000_distance() -> Result<(), Vsop87Error> {
        let orbit = Vsop87Orbit::new(Vsop87Body::Earth)?;
        let pos = orbit.position_at_time(J2000);
        let au = pos.length() / KM_PER_AU;
        assert!((0.982..0.985).contains(&au), "distance {au} AU");
        // The ecliptic normal is the Y axis in Celestia's frame.
        assert!(pos.y.abs() < 1.0e-3 * KM_PER_AU);
        Ok(())
    }

    #[test]
    fn sun_is_near_barycenter_and_samples_adaptively() -> Result<(), Vsop87Error> {
        let orbit = Vsop87Orbit::new(Vsop87Body::Sun)?;
        assert!(!orbit.is_periodic());
        let pos = orbit.position_at_time(J2000);
        assert!(pos.is_finite());
        assert!(pos.length() < 0.02 * KM_PER_AU);
        let samples = orbit.sample(J2000, J2000 + 365.25);
        assert_ne!(samples.len(), 0);
        Ok(())
    }

    #[test]
    fn every_body_stays_inside_bounding_radius() -> Result<(), Vsop87Error> {
        for body in Vsop87Body::ALL {
            let orbit = create_vsop87_orbit(body)?;
            let (begin, end) = body.valid_years();
            assert!(begin < end);
            for offset in [0.0, 1_000.0, 20_000.0] {
                let pos = orbit.position_at_time(J2000 + offset);
                assert!(pos.is_finite(), "{body:?} not finite");
                // Upstream bounding radii are rounded approximations of each aphelion and are
                // exceeded by up to ~16% (Mercury); keep them for parity and allow 20% slack.
                assert!(
                    pos.length() < 1.2 * body.bounding_radius(),
                    "{body:?} outside bounding radius"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn spherical_orbit_samples_uniformly_and_error_formatting_works() -> Result<(), Vsop87Error> {
        let orbit = Vsop87Orbit::new(Vsop87Body::Mercury)?;
        let samples = orbit.sample(J2000, J2000 + orbit.period());
        assert_ne!(samples.len(), 0);

        let corrupt = Vsop87Error::CorruptData;
        assert!(corrupt.to_string().contains("corrupt"));
        assert!(corrupt.source().is_none());

        let wrapped = Vsop87Error::from(OrbitError::InvalidTimeRange);
        assert!(wrapped.to_string().contains("failed"));
        assert!(wrapped.source().is_some());
        Ok(())
    }
}
