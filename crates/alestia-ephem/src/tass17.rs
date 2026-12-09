//! `TASS 1.7` analytical ephemerides for the eight major Saturnian moons.
//!
//! Covers Mimas, Enceladus, Tethys, Dione, Rhea, Titan, Hyperion, and Iapetus using the
//! Vienne & Duriez (1995) `TASS 1.7` theory. Coefficient tables are embedded from
//! `data/tass17.bin`, generated from Celestia's upstream `tass17.cpp` via `data/gen_tass17.py`.
//!
//! Reference: Vienne A., Duriez L., Astron. Astrophys. 297, 588 (1995).

use core::f64::consts::TAU;
use core::fmt;
use std::sync::OnceLock;

use alestia_astro::{J2000, KM_PER_AU};
use alestia_math::{DVec3, deg_to_rad};
use alestia_util::BinaryReader;

use crate::orbit::{
    AdaptiveSamplingParams, CachingOrbit, Orbit, OrbitSample, adaptive_sample_orbit,
};

const DATA: &[u8] = include_bytes!("../data/tass17.bin");
const MAGIC: &[u8; 8] = b"TASS17\x00\x01";
const MOON_COUNT: usize = 8;
const MAX_PREALLOC_ROWS: usize = 4096;

/// J1980.0 epoch (Julian Date `2444240.0`) used by the `TASS 1.7` major-moon series.
const J1980: f64 = 2_444_240.0;
const DAYS_PER_YEAR: f64 = 365.25;

/// Saturn equatorial ascending node and inclination (degrees, J2000 ecliptic).
const SAT_ASCENDING_NODE_DEG: f64 = 169.529_1;
const SAT_TILT_DEG: f64 = 28.051_2;

/// Gaussian gravitational constant converted to `rad / Julian year`.
const GAUSS_K_YEAR: f64 = 0.017_202_098_95 * DAYS_PER_YEAR;

/// Gravitational parameter `G * M_Saturn` in `AU^3 / yr^2`.
const GK1: f64 = (GAUSS_K_YEAR * GAUSS_K_YEAR) / 3_498.790;

/// Hyperion-specific constants from the `TASS 1.7` theory.
const HYPERION_P0: f64 = -0.157_468_606_578_074_7e-2;
const HYPERION_Q0: f64 = 0.434_868_361_050_093_9e1;
const HYPERION_MEAN_MOTION_LONG: f64 = 0.295_308_813_869_505_5;
const HYPERION_TAM: f64 = 0.333_333_333_333_3e8;
const HYPERION_AM: f64 = 0.295_308_813_869_5;

/// Major Saturnian moon supported by the `TASS 1.7` theory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tass17Moon {
    /// Saturn I — Mimas.
    Mimas,
    /// Saturn II — Enceladus.
    Enceladus,
    /// Saturn III — Tethys.
    Tethys,
    /// Saturn IV — Dione.
    Dione,
    /// Saturn V — Rhea.
    Rhea,
    /// Saturn VI — Titan.
    Titan,
    /// Saturn VII — Hyperion.
    Hyperion,
    /// Saturn VIII — Iapetus.
    Iapetus,
}

#[derive(Clone, Copy, Debug)]
struct MajorMoonParams {
    id_index: usize,
    al0: f64,
    an0: f64,
    tam: f64,
    am: f64,
    term_indices: [usize; 4],
}

impl Tass17Moon {
    /// All eight Saturnian moons in canonical `TASS 1.7` order.
    pub const ALL: [Self; MOON_COUNT] = [
        Self::Mimas,
        Self::Enceladus,
        Self::Tethys,
        Self::Dione,
        Self::Rhea,
        Self::Titan,
        Self::Hyperion,
        Self::Iapetus,
    ];

    const fn index(self) -> usize {
        self as usize
    }

    /// Resolve a Celestia `CustomOrbit` identifier (e.g. `"tass17-titan"` or `"titan"`).
    #[must_use]
    pub fn from_custom_name(name: &str) -> Option<Self> {
        let normalized = name.trim().to_ascii_lowercase();
        let trimmed = normalized.strip_prefix("tass17-").unwrap_or(&normalized);
        match trimmed {
            "mimas" => Some(Self::Mimas),
            "enceladus" => Some(Self::Enceladus),
            "tethys" => Some(Self::Tethys),
            "dione" => Some(Self::Dione),
            "rhea" => Some(Self::Rhea),
            "titan" => Some(Self::Titan),
            "hyperion" => Some(Self::Hyperion),
            "iapetus" => Some(Self::Iapetus),
            _ => None,
        }
    }

    /// Mean orbital period in days.
    #[must_use]
    pub const fn period(self) -> f64 {
        match self {
            Self::Mimas => 0.942_421_8,
            Self::Enceladus => 1.370_218,
            Self::Tethys => 1.887_802,
            Self::Dione => 2.736_915,
            Self::Rhea => 4.517_500,
            Self::Titan => 15.945_447_58,
            Self::Hyperion => 21.276_609,
            Self::Iapetus => 79.330_183,
        }
    }

    /// Nominal apoapsis radius bound in kilometers (before the `1.2x` orbit safety factor).
    #[must_use]
    pub const fn nominal_bounding_radius(self) -> f64 {
        match self {
            Self::Mimas => 189_000.0,
            Self::Enceladus => 239_000.0,
            Self::Tethys => 295_000.0,
            Self::Dione => 378_000.0,
            Self::Rhea => 528_000.0,
            Self::Titan => 1_260_000.0,
            Self::Hyperion => 1_640_000.0,
            Self::Iapetus => 3_660_000.0,
        }
    }

    const fn term_indices(self) -> [usize; 4] {
        match self {
            Self::Mimas => [8, 14, 52, 84],
            Self::Enceladus => [3, 12, 25, 30],
            Self::Tethys => [4, 16, 39, 73],
            Self::Dione => [10, 26, 47, 56],
            Self::Rhea => [11, 27, 48, 57],
            Self::Titan => [7, 25, 60, 82],
            Self::Hyperion => [109, 339, 534, 595],
            Self::Iapetus => [100, 319, 503, 583],
        }
    }

    const fn major_params(self) -> Option<MajorMoonParams> {
        match self {
            Self::Mimas => Some(MajorMoonParams {
                id_index: 0,
                al0: 0.182_248_492_606_248_6,
                an0: 0.243_514_429_643_747_5e4,
                tam: 0.157_728_706_624_6e8,
                am: 0.666_706_172_878_2e1,
                term_indices: self.term_indices(),
            }),
            Self::Enceladus => Some(MajorMoonParams {
                id_index: 1,
                al0: 0.799_771_665_709_021_5,
                an0: 0.167_486_729_849_769_6e4,
                tam: 0.666_666_666_666_7e7,
                am: 0.458_553_675_153_4e1,
                term_indices: self.term_indices(),
            }),
            Self::Tethys => Some(MajorMoonParams {
                id_index: 2,
                al0: 0.523_910_936_541_444_7e1,
                an0: 0.121_566_392_905_617_7e4,
                tam: 0.943_396_226_415_1e6,
                am: 0.332_830_644_505_5e1,
                term_indices: self.term_indices(),
            }),
            Self::Dione => Some(MajorMoonParams {
                id_index: 3,
                al0: 0.199_459_258_527_906_0e1,
                an0: 0.838_510_870_359_547_7e3,
                tam: 0.509_424_350_484_0e6,
                am: 0.229_571_764_643_3e1,
                term_indices: self.term_indices(),
            }),
            Self::Rhea => Some(MajorMoonParams {
                id_index: 4,
                al0: 0.622_134_094_793_212_5e1,
                an0: 0.508_009_319_753_336_0e3,
                tam: 0.231_481_481_481_5e6,
                am: 0.139_085_371_595_7e1,
                term_indices: self.term_indices(),
            }),
            Self::Titan => Some(MajorMoonParams {
                id_index: 5,
                al0: 0.493_679_216_807_981_6e1,
                an0: 0.143_924_047_849_139_9e3,
                tam: 0.422_586_397_789_0e4,
                am: 0.394_042_567_691_0,
                term_indices: self.term_indices(),
            }),
            Self::Hyperion => None,
            Self::Iapetus => Some(MajorMoonParams {
                id_index: 7,
                al0: 0.166_125_030_225_152_7,
                an0: 0.289_285_223_300_616_7e2,
                tam: 0.322_580_645_161_3e6,
                am: 0.792_019_776_319_3e-1,
                term_indices: self.term_indices(),
            }),
        }
    }
}

/// Errors from constructing a `TASS 1.7` orbit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tass17Error {
    /// Embedded `TASS 1.7` binary table data failed validation or decoding.
    CorruptData,
}

impl fmt::Display for Tass17Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorruptData => write!(f, "embedded TASS17 series data is corrupt"),
        }
    }
}

impl std::error::Error for Tass17Error {}

#[derive(Clone, Copy, Debug)]
struct ApfTerm {
    ampl: f64,
    phas: f64,
    freq: f64,
}

#[derive(Debug)]
struct MoonTable {
    terms: Vec<[i8; 8]>,
    apf: Vec<ApfTerm>,
}

#[derive(Debug)]
struct Tass17Tables {
    moons: Vec<MoonTable>,
}

fn read_count(reader: &mut BinaryReader<'_>) -> Result<usize, Tass17Error> {
    let raw = reader.read_le_u32().map_err(|_| Tass17Error::CorruptData)?;
    Ok(usize::try_from(raw).unwrap_or(0))
}

fn parse_tables(bytes: &[u8]) -> Result<Tass17Tables, Tass17Error> {
    let mut reader = BinaryReader::new(bytes);
    let header = reader
        .read_bytes(MAGIC.len())
        .map_err(|_| Tass17Error::CorruptData)?;
    if header != MAGIC {
        return Err(Tass17Error::CorruptData);
    }

    let mut moons = Vec::with_capacity(MOON_COUNT);
    for moon in Tass17Moon::ALL {
        let term_count = read_count(&mut reader)?;
        let expected_terms = if moon == Tass17Moon::Hyperion {
            0
        } else {
            moon.term_indices()[3]
        };
        if term_count != expected_terms {
            return Err(Tass17Error::CorruptData);
        }

        let mut terms = Vec::with_capacity(term_count.min(MAX_PREALLOC_ROWS));
        for _ in 0..term_count {
            let raw = reader.read_bytes(8).map_err(|_| Tass17Error::CorruptData)?;
            let mut coeffs = [0_i8; 8];
            for (dst, &src) in coeffs.iter_mut().zip(raw) {
                *dst = i8::from_le_bytes([src]);
            }
            terms.push(coeffs);
        }

        let apf_count = read_count(&mut reader)?;
        if apf_count < moon.term_indices()[3] {
            return Err(Tass17Error::CorruptData);
        }
        let mut apf = Vec::with_capacity(apf_count.min(MAX_PREALLOC_ROWS));
        for _ in 0..apf_count {
            let ampl = reader.read_le_f64().map_err(|_| Tass17Error::CorruptData)?;
            let phas = reader.read_le_f64().map_err(|_| Tass17Error::CorruptData)?;
            let freq = reader.read_le_f64().map_err(|_| Tass17Error::CorruptData)?;
            apf.push(ApfTerm { ampl, phas, freq });
        }

        moons.push(MoonTable { terms, apf });
    }

    Ok(Tass17Tables { moons })
}

fn tables() -> Result<&'static Tass17Tables, Tass17Error> {
    static TABLES: OnceLock<Option<Tass17Tables>> = OnceLock::new();
    TABLES
        .get_or_init(|| parse_tables(DATA).ok())
        .as_ref()
        .ok_or(Tass17Error::CorruptData)
}

fn calc_longitudes(all_moons: &[MoonTable], t_years: f64) -> [f64; MOON_COUNT] {
    let mut dlo = [0.0_f64; MOON_COUNT];
    for moon in Tass17Moon::ALL {
        if moon == Tass17Moon::Hyperion {
            continue;
        }
        let idx = moon.index();
        let start = moon.term_indices()[3];
        if let Some(table) = all_moons.get(idx)
            && let Some(tail) = table.apf.get(start..)
        {
            let mut sum = 0.0;
            for item in tail {
                sum += item.ampl * t_years.mul_add(item.freq, item.phas).sin();
            }
            dlo[idx] = sum;
        }
    }
    dlo
}

fn major_term_angle(coeffs: [i8; 8], item: ApfTerm, dlo: &[f64; MOON_COUNT], t_years: f64) -> f64 {
    let mut phase = item.phas;
    for (coeff, &lon) in coeffs.iter().zip(dlo.iter()) {
        phase += f64::from(*coeff) * lon;
    }
    t_years.mul_add(item.freq, phase)
}

fn elliptic_to_rectangular(elem: [f64; 6], tam: f64, am: f64) -> DVec3 {
    let mass_ratio = 1.0 / tam;
    let mean_motion_yr = am * DAYS_PER_YEAR;
    let adj_motion = mean_motion_yr * (1.0 + elem[0]);
    let mu_sat = GK1 * (1.0 + mass_ratio);
    let semi_major = (mu_sat / (adj_motion * adj_motion)).cbrt();
    let mean_lon = elem[1];
    let ecc_k = elem[2];
    let ecc_h = elem[3];

    let (sin_rl, cos_rl) = mean_lon.sin_cos();
    let mut eccentric_lon = mean_lon - ecc_k * sin_rl + ecc_h * cos_rl;
    for _ in 0..6 {
        let (sin_f, cos_f) = eccentric_lon.sin_cos();
        let delta = (mean_lon - eccentric_lon + ecc_k * sin_f - ecc_h * cos_f)
            / (1.0 - ecc_k * cos_f - ecc_h * sin_f);
        eccentric_lon += delta;
    }

    let (sin_f, cos_f) = eccentric_lon.sin_cos();
    let dlf = -ecc_k * sin_f + ecc_h * cos_f;
    let phi = (1.0 - ecc_k * ecc_k - ecc_h * ecc_h).sqrt();
    let psi = 1.0 / (1.0 + phi);
    let x1 = semi_major * (cos_f - ecc_k - psi * ecc_h * dlf);
    let y1 = semi_major * (sin_f - ecc_h + psi * ecc_k * dlf);

    let e4 = elem[4];
    let e5 = elem[5];
    let dwho = 2.0 * (1.0 - e5 * e5 - e4 * e4).sqrt();
    let rot_xx = 1.0 - 2.0 * e5 * e5;
    let rot_yy = 1.0 - 2.0 * e4 * e4;
    let rot_xy = 2.0 * e5 * e4;
    let tx = x1 * rot_xx + y1 * rot_xy;
    let ty = x1 * rot_xy + y1 * rot_yy;
    let tz = (-x1 * e5 + y1 * e4) * dwho;

    let (sin_i, cos_i) = deg_to_rad(SAT_TILT_DEG).sin_cos();
    let (sin_o, cos_o) = deg_to_rad(SAT_ASCENDING_NODE_DEG).sin_cos();
    let x = cos_o * tx - sin_o * cos_i * ty + sin_o * sin_i * tz;
    let y = sin_o * tx + cos_o * cos_i * ty - cos_o * sin_i * tz;
    let z = sin_i * ty + cos_i * tz;

    DVec3::new(x, z, -y) * KM_PER_AU
}

fn compute_major_moon(
    all_moons: &[MoonTable],
    table: &MoonTable,
    params: MajorMoonParams,
    jd: f64,
) -> DVec3 {
    let t_years = (jd - J1980) / DAYS_PER_YEAR;
    let dlo = calc_longitudes(all_moons, t_years);
    let [i0, i1, i2, i3] = params.term_indices;

    let mut p_sum = 0.0;
    if let (Some(ts), Some(apfs)) = (table.terms.get(0..i0), table.apf.get(0..i0)) {
        for (&coeffs, &item) in ts.iter().zip(apfs) {
            let wt = major_term_angle(coeffs, item, &dlo, t_years);
            p_sum += item.ampl * wt.cos();
        }
    }

    let mut lon_sum = dlo[params.id_index] + params.al0;
    if let (Some(ts), Some(apfs)) = (table.terms.get(i0..i1), table.apf.get(i0..i1)) {
        for (&coeffs, &item) in ts.iter().zip(apfs) {
            let wt = major_term_angle(coeffs, item, &dlo, t_years);
            lon_sum += item.ampl * wt.sin();
        }
    }
    lon_sum += params.an0 * t_years;
    let (sin_l, cos_l) = lon_sum.sin_cos();
    let lambda = sin_l.atan2(cos_l);

    let (mut ecc_x, mut ecc_y) = (0.0, 0.0);
    if let (Some(ts), Some(apfs)) = (table.terms.get(i1..i2), table.apf.get(i1..i2)) {
        for (&coeffs, &item) in ts.iter().zip(apfs) {
            let (sin_w, cos_w) = major_term_angle(coeffs, item, &dlo, t_years).sin_cos();
            ecc_x += item.ampl * cos_w;
            ecc_y += item.ampl * sin_w;
        }
    }

    let (mut inc_x, mut inc_y) = (0.0, 0.0);
    if let (Some(ts), Some(apfs)) = (table.terms.get(i2..i3), table.apf.get(i2..i3)) {
        for (&coeffs, &item) in ts.iter().zip(apfs) {
            let (sin_w, cos_w) = major_term_angle(coeffs, item, &dlo, t_years).sin_cos();
            inc_x += item.ampl * cos_w;
            inc_y += item.ampl * sin_w;
        }
    }

    let elem = [p_sum, lambda, ecc_x, ecc_y, inc_x, inc_y];
    elliptic_to_rectangular(elem, params.tam, params.am)
}

fn compute_hyperion(table: &MoonTable, jd: f64) -> DVec3 {
    let t_days = jd - J2000;
    let [i0, i1, i2, i3] = Tass17Moon::Hyperion.term_indices();

    let mut p_val = HYPERION_P0;
    if let Some(slice) = table.apf.get(0..i0) {
        for &item in slice {
            p_val += item.ampl * t_days.mul_add(item.freq, item.phas).cos();
        }
    }

    let mut q_val = HYPERION_Q0;
    if let Some(slice) = table.apf.get(i0..i1) {
        for &item in slice {
            q_val += item.ampl * t_days.mul_add(item.freq, item.phas).sin();
        }
    }

    let (mut ecc_re, mut ecc_im) = (0.0, 0.0);
    if let Some(slice) = table.apf.get(i1..i2) {
        for &item in slice {
            let (sin_w, cos_w) = t_days.mul_add(item.freq, item.phas).sin_cos();
            ecc_re += item.ampl * cos_w;
            ecc_im += item.ampl * sin_w;
        }
    }

    let (mut zeta_re, mut zeta_im) = (0.0, 0.0);
    if let Some(slice) = table.apf.get(i2..i3) {
        for &item in slice {
            let (sin_w, cos_w) = t_days.mul_add(item.freq, item.phas).sin_cos();
            zeta_re += item.ampl * cos_w;
            zeta_im += item.ampl * sin_w;
        }
    }

    let mut vl = HYPERION_MEAN_MOTION_LONG.mul_add(t_days, q_val) % TAU;
    if vl < 0.0 {
        vl += TAU;
    }

    let elem = [p_val, vl, ecc_re, ecc_im, zeta_re, zeta_im];
    elliptic_to_rectangular(elem, HYPERION_TAM, HYPERION_AM)
}

/// Analytical `TASS 1.7` Saturnian moon orbit.
#[derive(Debug)]
pub struct Tass17Orbit {
    moon: Tass17Moon,
    tables: &'static Tass17Tables,
}

impl Tass17Orbit {
    /// Construct a `TASS 1.7` analytical orbit for `moon`.
    ///
    /// # Errors
    /// Returns [`Tass17Error::CorruptData`] if the embedded binary tables fail decoding.
    pub fn new(moon: Tass17Moon) -> Result<Self, Tass17Error> {
        let loaded = tables()?;
        if loaded.moons.get(moon.index()).is_none() {
            return Err(Tass17Error::CorruptData);
        }
        Ok(Self {
            moon,
            tables: loaded,
        })
    }

    /// Return the Saturnian moon evaluated by this orbit.
    #[must_use]
    pub const fn moon(&self) -> Tass17Moon {
        self.moon
    }
}

impl Orbit for Tass17Orbit {
    fn position_at_time(&self, tdb: f64) -> DVec3 {
        let Some(table) = self.tables.moons.get(self.moon.index()) else {
            return DVec3::ZERO;
        };
        match self.moon.major_params() {
            Some(params) => compute_major_moon(&self.tables.moons, table, params, tdb),
            None => compute_hyperion(table, tdb),
        }
    }

    fn period(&self) -> f64 {
        self.moon.period()
    }

    fn bounding_radius(&self) -> f64 {
        self.moon.nominal_bounding_radius() * 1.2
    }

    fn is_periodic(&self) -> bool {
        true
    }

    fn sample(&self, start_time: f64, end_time: f64) -> Vec<OrbitSample> {
        let step = self.period() / 150.0;
        let params = AdaptiveSamplingParams {
            tolerance: 1.0,
            start_step: step,
            min_step: step,
            max_step: step,
        };
        adaptive_sample_orbit(self, start_time, end_time, params)
    }
}

/// Build a cached `TASS 1.7` orbit for `moon`, matching upstream `CreateTASS17*Orbit`.
///
/// # Errors
/// Returns [`Tass17Error::CorruptData`] if the embedded tables fail decoding.
pub fn create_tass17_orbit(moon: Tass17Moon) -> Result<CachingOrbit<Tass17Orbit>, Tass17Error> {
    Ok(CachingOrbit::new(Tass17Orbit::new(moon)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JD_1900: f64 = 2_415_020.5;
    const JD_2100: f64 = 2_488_069.5;

    /// Exact upstream Celestia `tass17.cpp` reference vectors (km) at 1900, J2000, and 2100.
    const REFERENCE_VECTORS: &[(f64, Tass17Moon, [f64; 3])] = &[
        (
            JD_1900,
            Tass17Moon::Mimas,
            [
                48_439.915_561_465,
                79_757.573_909_673,
                163_927.815_450_430,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Enceladus,
            [
                188_847.935_961_349,
                53_013.692_893_692,
                135_978.797_380_149,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Tethys,
            [
                -18_260.574_203_815,
                -132_033.308_285_996,
                -262_730.026_664_526,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Dione,
            [
                -63_458.767_372_254,
                177_660.271_876_456,
                327_180.318_743_749,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Rhea,
            [
                -423_637.807_664_219,
                -109_590.998_123_361,
                -294_366.578_053_998,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Titan,
            [
                318_576.419_485_014,
                500_338.252_016_616,
                1_027_326.650_913_152,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Hyperion,
            [
                -1_451_062.055_078_543,
                370_068.234_724_126,
                493_171.868_206_314,
            ],
        ),
        (
            JD_1900,
            Tass17Moon::Iapetus,
            [
                870_558.352_083_031,
                -1_036_146.708_032_595,
                -3_264_874.899_665_037,
            ],
        ),
        (
            J2000,
            Tass17Moon::Mimas,
            [
                139_605.305_546_413,
                45_269.154_367_752,
                108_912.660_159_365,
            ],
        ),
        (
            J2000,
            Tass17Moon::Enceladus,
            [
                161_863.138_952_933,
                67_691.551_648_989,
                159_176.815_318_433,
            ],
        ),
        (
            J2000,
            Tass17Moon::Tethys,
            [
                217_131.644_269_486,
                70_529.520_965_340,
                186_380.437_715_063,
            ],
        ),
        (
            J2000,
            Tass17Moon::Dione,
            [
                228_652.605_682_160,
                121_166.711_290_218,
                273_734.066_628_399,
            ],
        ),
        (
            J2000,
            Tass17Moon::Rhea,
            [
                -524_760.891_090_587,
                54_771.438_272_939,
                1_540.994_613_623,
            ],
        ),
        (
            J2000,
            Tass17Moon::Titan,
            [
                -946_986.247_910_518,
                -302_920.111_415_539,
                -766_788.010_328_872,
            ],
        ),
        (
            J2000,
            Tass17Moon::Hyperion,
            [
                172_377.542_721_373,
                -658_925.568_706_980,
                -1_275_481.180_366_595,
            ],
        ),
        (
            J2000,
            Tass17Moon::Iapetus,
            [
                -2_854_195.319_735_983,
                1_050_537.006_357_331,
                2_019_278.119_781_160,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Mimas,
            [
                -61_504.479_496_202,
                91_556.196_620_063,
                151_941.096_343_161,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Enceladus,
            [
                132_950.438_800_198,
                81_468.963_588_794,
                180_204.257_114_772,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Tethys,
            [
                -291_412.506_762_317,
                38_787.365_598_553,
                20_126.369_671_673,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Dione,
            [
                375_549.188_178_018,
                -14_368.129_469_822,
                42_048.588_170_956,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Rhea,
            [
                -390_116.542_805_836,
                194_833.193_410_165,
                296_907.445_946_411,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Titan,
            [
                1_166_990.386_037_116,
                9_144.840_385_181,
                249_641.786_639_410,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Hyperion,
            [
                655_776.257_261_870,
                483_573.200_365_709,
                1_048_434.436_792_090,
            ],
        ),
        (
            JD_2100,
            Tass17Moon::Iapetus,
            [
                3_389_326.821_496_040,
                -693_868.905_827_842,
                -81_573.706_015_085,
            ],
        ),
    ];

    #[test]
    fn embedded_data_decodes_and_rejects_corrupt_or_truncated_input() -> Result<(), Tass17Error> {
        let parsed = tables()?;
        assert_eq!(parsed.moons.len(), MOON_COUNT);
        assert!(parse_tables(&[]).is_err());
        assert!(parse_tables(b"BADMAGIC").is_err());
        assert!(parse_tables(&DATA[..DATA.len() - 1]).is_err());
        Ok(())
    }

    #[test]
    fn custom_names_resolve_all_eight_moons() {
        let names = [
            ("tass17-mimas", Tass17Moon::Mimas),
            ("TASS17-Enceladus", Tass17Moon::Enceladus),
            ("tethys", Tass17Moon::Tethys),
            ("tass17-dione", Tass17Moon::Dione),
            ("tass17-rhea", Tass17Moon::Rhea),
            ("tass17-titan", Tass17Moon::Titan),
            ("tass17-hyperion", Tass17Moon::Hyperion),
            ("tass17-iapetus", Tass17Moon::Iapetus),
        ];
        for (name, expected) in names {
            assert_eq!(Tass17Moon::from_custom_name(name), Some(expected));
        }
        assert_eq!(Tass17Moon::from_custom_name("tass17-phobos"), None);
    }

    #[test]
    fn matches_upstream_reference_vectors_1900_to_2100() -> Result<(), Tass17Error> {
        for &(jd, moon, expected) in REFERENCE_VECTORS {
            let orbit = Tass17Orbit::new(moon)?;
            let pos = orbit.position_at_time(jd);
            let exp = DVec3::from_array(expected);
            let err_km = (pos - exp).length();
            let err_au = err_km / KM_PER_AU;
            assert!(
                err_km < 1.0e-5 && err_au < 1.0e-12,
                "{moon:?} at JD {jd}: err {err_km} km ({err_au} AU), got {pos:?}",
            );
        }
        Ok(())
    }

    #[test]
    fn every_moon_stays_within_bounding_radius_and_samples_cleanly() -> Result<(), Tass17Error> {
        for moon in Tass17Moon::ALL {
            let raw = Tass17Orbit::new(moon)?;
            assert_eq!(raw.moon(), moon);
            assert!(raw.is_periodic());
            assert!(raw.period() > 0.0);

            let cached = create_tass17_orbit(moon)?;
            for offset in [-365.25, 0.0, 100.0, 3_652.5] {
                let jd = J2000 + offset;
                let p1 = cached.position_at_time(jd);
                let p2 = cached.position_at_time(jd);
                assert_eq!(p1, p2);
                assert!(p1.is_finite(), "{moon:?} not finite");
                assert!(
                    p1.length() < cached.bounding_radius(),
                    "{moon:?} radius {} exceeded bounding {}",
                    p1.length(),
                    cached.bounding_radius(),
                );
            }

            let samples = raw.sample(J2000, J2000 + raw.period());
            assert!(!samples.is_empty(), "{moon:?} produced empty sample list");
        }
        Ok(())
    }
}
