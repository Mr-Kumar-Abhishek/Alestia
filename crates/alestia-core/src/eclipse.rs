//! Solar and lunar eclipse prediction engine (`FR-031`).
//!
//! Computes penumbral start, greatest eclipse, and penumbral end windows using 3D umbral/penumbral
//! shadow-cone geometry over arbitrary [`Orbit`] implementations, plus a built-in Meeus/ELP2000
//! lunar orbit for Earth–Moon eclipse verification.

use alestia_astro::{J2000, KM_PER_AU};
use alestia_ephem::Orbit;
use alestia_math::{DVec3, deg_to_rad};

/// Classification of an eclipse event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EclipseKind {
    /// Satellite casts shadow on host planet (e.g. Moon eclipsing Sun as seen from Earth).
    Solar,
    /// Host planet casts shadow on satellite (e.g. Earth's shadow falling on Moon).
    Lunar,
}

/// Predicted eclipse interval and geometry metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct EclipseEvent {
    /// Solar or lunar eclipse.
    pub kind: EclipseKind,
    /// Name of the shadow-casting body.
    pub occulter: String,
    /// Name of the eclipsed body.
    pub receiver: String,
    /// First penumbral contact (Julian Date TDB).
    pub start_jd: f64,
    /// Instant of greatest eclipse / minimum axis separation (Julian Date TDB).
    pub max_jd: f64,
    /// Last penumbral contact (Julian Date TDB).
    pub end_jd: f64,
    /// Minimum perpendicular distance from shadow axis to receiver center (km).
    pub min_separation_km: f64,
    /// `true` when the umbral cone intersects the receiver (total/central eclipse).
    pub umbral: bool,
}

/// Physical parameters for a star–planet–moon eclipse search.
pub struct EclipseSearchParams<'a> {
    /// Host planet name (e.g. `"Earth"`).
    pub planet_name: &'a str,
    /// Satellite name (e.g. `"Moon"`).
    pub moon_name: &'a str,
    /// Star radius in km (e.g. `SOLAR_RADIUS`).
    pub star_radius_km: f64,
    /// Planet radius in km (e.g. `EARTH_RADIUS`).
    pub planet_radius_km: f64,
    /// Satellite radius in km (e.g. `1737.4`).
    pub moon_radius_km: f64,
    /// Heliocentric planet orbit (positions in km).
    pub planet_orbit: &'a dyn Orbit,
    /// Planetocentric satellite orbit (positions in km).
    pub moon_orbit: &'a dyn Orbit,
}

/// Search for solar and/or lunar eclipses between `start_jd` and `end_jd` (TDB).
///
/// Uses coarse sampling (`step_days`, default `0.02` d ≈ 29 min if `<= 0`) followed by
/// golden-section refinement of greatest eclipse and bisection of first/last contact to `< 1 s`.
#[must_use]
pub fn find_eclipses(
    params: &EclipseSearchParams<'_>,
    start_jd: f64,
    end_jd: f64,
    kind: EclipseKind,
    step_days: f64,
) -> Vec<EclipseEvent> {
    if !start_jd.is_finite() || !end_jd.is_finite() || end_jd <= start_jd {
        return Vec::new();
    }
    let dt = if step_days.is_finite() && step_days > 1e-5 {
        step_days
    } else {
        0.02
    };

    let mut events = Vec::new();
    let mut t = start_jd;
    let mut prev_margin = shadow_margin_km(params, t, kind);
    let mut in_eclipse = prev_margin <= 0.0;
    let mut bracket_start = t;

    while t < end_jd {
        let next_t = (t + dt).min(end_jd);
        let next_margin = shadow_margin_km(params, next_t, kind);

        if !in_eclipse && next_margin <= 0.0 {
            in_eclipse = true;
            bracket_start = bisect_contact(params, t, next_t, kind, true);
        } else if in_eclipse && next_margin > 0.0 {
            in_eclipse = false;
            let contact_end = bisect_contact(params, t, next_t, kind, false);
            let max_jd = refine_minimum(params, bracket_start, contact_end, kind);
            let (sep_km, umbral) = evaluate_at(params, max_jd, kind);
            let (occulter, receiver) = match kind {
                EclipseKind::Solar => (params.moon_name, params.planet_name),
                EclipseKind::Lunar => (params.planet_name, params.moon_name),
            };
            events.push(EclipseEvent {
                kind,
                occulter: occulter.to_owned(),
                receiver: receiver.to_owned(),
                start_jd: bracket_start,
                max_jd,
                end_jd: contact_end,
                min_separation_km: sep_km,
                umbral,
            });
        } else if !in_eclipse && prev_margin > 0.0 && next_margin > 0.0 {
            // Check midpoint in case a brief graze dipped below 0 within one step
            let mid = f64::midpoint(t, next_t);
            if shadow_margin_km(params, mid, kind) <= 0.0 {
                let c_start = bisect_contact(params, t, mid, kind, true);
                let c_end = bisect_contact(params, mid, next_t, kind, false);
                let max_jd = refine_minimum(params, c_start, c_end, kind);
                let (sep_km, umbral) = evaluate_at(params, max_jd, kind);
                let (occulter, receiver) = match kind {
                    EclipseKind::Solar => (params.moon_name, params.planet_name),
                    EclipseKind::Lunar => (params.planet_name, params.moon_name),
                };
                events.push(EclipseEvent {
                    kind,
                    occulter: occulter.to_owned(),
                    receiver: receiver.to_owned(),
                    start_jd: c_start,
                    max_jd,
                    end_jd: c_end,
                    min_separation_km: sep_km,
                    umbral,
                });
            }
        }

        prev_margin = next_margin;
        t = next_t;
    }

    events
}

/// Negative when penumbral shadow intersects receiver; positive outside eclipse.
fn shadow_margin_km(params: &EclipseSearchParams<'_>, t_jd: f64, kind: EclipseKind) -> f64 {
    let p_planet = params.planet_orbit.position_at_time(t_jd);
    let p_moon_rel = params.moon_orbit.position_at_time(t_jd);
    let p_moon = p_planet + p_moon_rel;

    let (occ_pos, rec_pos, r_occ, r_rec) = match kind {
        EclipseKind::Solar => (
            p_moon,
            p_planet,
            params.moon_radius_km,
            params.planet_radius_km,
        ),
        EclipseKind::Lunar => (
            p_planet,
            p_moon,
            params.planet_radius_km,
            params.moon_radius_km,
        ),
    };

    let s = occ_pos.length();
    if s <= 1.0 {
        return f64::INFINITY;
    }
    let axis = occ_pos / s;
    let proj = rec_pos.dot(axis);
    let shadow_dist = proj - s;
    if shadow_dist <= 0.0 {
        // Occulter is behind the receiver relative to the Sun.
        return 1.0e12 + (-shadow_dist);
    }

    let perp = (rec_pos - axis * proj).length();
    let r_penumbra = r_occ + shadow_dist * (params.star_radius_km + r_occ) / s;
    perp - (r_rec + r_penumbra)
}

fn evaluate_at(params: &EclipseSearchParams<'_>, t_jd: f64, kind: EclipseKind) -> (f64, bool) {
    let p_planet = params.planet_orbit.position_at_time(t_jd);
    let p_moon = p_planet + params.moon_orbit.position_at_time(t_jd);
    let (occ_pos, rec_pos, r_occ, r_rec) = match kind {
        EclipseKind::Solar => (
            p_moon,
            p_planet,
            params.moon_radius_km,
            params.planet_radius_km,
        ),
        EclipseKind::Lunar => (
            p_planet,
            p_moon,
            params.planet_radius_km,
            params.moon_radius_km,
        ),
    };
    let s = occ_pos.length();
    let axis = occ_pos / s;
    let proj = rec_pos.dot(axis);
    let shadow_dist = (proj - s).max(0.0);
    let perp = (rec_pos - axis * proj).length();
    let r_umbra = r_occ - shadow_dist * (params.star_radius_km - r_occ) / s;
    let umbral = match kind {
        EclipseKind::Solar => perp <= r_rec + r_umbra.abs(),
        EclipseKind::Lunar => r_umbra > 0.0 && perp <= r_rec + r_umbra,
    };
    (perp, umbral)
}

fn bisect_contact(
    params: &EclipseSearchParams<'_>,
    mut lo: f64,
    mut hi: f64,
    kind: EclipseKind,
    entering: bool,
) -> f64 {
    for _ in 0..40 {
        let mid = f64::midpoint(lo, hi);
        let inside = shadow_margin_km(params, mid, kind) <= 0.0;
        if inside == entering {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    f64::midpoint(lo, hi)
}

fn refine_minimum(
    params: &EclipseSearchParams<'_>,
    mut a: f64,
    mut b: f64,
    kind: EclipseKind,
) -> f64 {
    const INV_PHI: f64 = 0.618_033_988_749_894_9;
    let mut c = b - INV_PHI * (b - a);
    let mut d = a + INV_PHI * (b - a);
    let mut fc = shadow_margin_km(params, c, kind);
    let mut fd = shadow_margin_km(params, d, kind);
    for _ in 0..50 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - INV_PHI * (b - a);
            fc = shadow_margin_km(params, c, kind);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + INV_PHI * (b - a);
            fd = shadow_margin_km(params, d, kind);
        }
    }
    f64::midpoint(a, b)
}

/// Truncated ELP-2000/82 geocentric lunar ephemeris (Meeus *Astronomical Algorithms*, Ch. 47).
///
/// Evaluates the Moon's ecliptic position in Celestia's `(x, y, z) = (x_ecl, z_ecl, -y_ecl)` km
/// frame, matching [`alestia_ephem::vsop87::Vsop87Orbit`].
#[derive(Clone, Copy, Debug, Default)]
pub struct MeeusLunarOrbit;

impl Orbit for MeeusLunarOrbit {
    fn position_at_time(&self, tdb_jd: f64) -> DVec3 {
        let centuries = (tdb_jd - J2000) / 36_525.0;
        let t2 = centuries * centuries;
        let t3 = t2 * centuries;
        let t4 = t3 * centuries;

        // Fundamental arguments in degrees (Meeus Ch. 47)
        let l_prime = 218.316_447_7 + 481_267.881_234_21 * centuries - 0.001_578_6 * t2
            + t3 / 538_841.0
            - t4 / 65_194_000.0;
        let elong_d = deg_to_rad(
            297.850_192_1 + 445_267.111_403_4 * centuries - 0.001_881_9 * t2 + t3 / 545_868.0
                - t4 / 113_065_000.0,
        );
        let sun_anom_m = deg_to_rad(
            357.529_109_2 + 35_999.050_290_9 * centuries - 0.000_153_6 * t2 + t3 / 24_490_000.0,
        );
        let moon_anom_mp = deg_to_rad(
            134.963_396_4 + 477_198.867_505_5 * centuries + 0.008_741_4 * t2 + t3 / 69_699.0
                - t4 / 14_712_000.0,
        );
        let arg_lat_f = deg_to_rad(
            93.272_095_0 + 483_202.017_523_3 * centuries - 0.003_653_9 * t2 - t3 / 3_526_000.0
                + t4 / 863_310_000.0,
        );
        let ecc_e = 1.0 - 0.002_516 * centuries - 0.000_007_4 * t2;
        let ecc_e2 = ecc_e * ecc_e;

        // Principal longitude (1e-6 deg) and distance (1e-3 km) periodic terms (Table 47.A)
        let lon_terms: &[(i8, i8, i8, i8, f64, f64)] = &[
            (0, 0, 1, 0, 6_288_774.0, -20_905_355.0),
            (2, 0, -1, 0, 1_274_027.0, -3_699_111.0),
            (2, 0, 0, 0, 658_314.0, -2_955_968.0),
            (0, 0, 2, 0, 213_618.0, -569_925.0),
            (0, 1, 0, 0, -185_116.0, 48_888.0),
            (0, 0, 0, 2, -114_332.0, -3_149.0),
            (2, 0, -2, 0, 58_793.0, 246_158.0),
            (2, -1, -1, 0, 57_066.0, -152_138.0),
            (2, 0, 1, 0, 53_322.0, -170_733.0),
            (2, -1, 0, 0, 45_758.0, -204_586.0),
            (0, 1, -1, 0, -40_923.0, -129_620.0),
            (1, 0, 0, 0, -34_720.0, 108_743.0),
            (0, 1, 1, 0, -30_383.0, 104_755.0),
            (2, 0, 0, -2, 15_327.0, 10_321.0),
            (0, 0, 1, 2, -12_528.0, 0.0),
            (0, 0, 1, -2, 10_980.0, 79_661.0),
            (4, 0, -1, 0, 10_675.0, -34_782.0),
            (0, 0, 3, 0, 10_034.0, -23_210.0),
            (4, 0, -2, 0, 8_548.0, -21_636.0),
            (2, 1, -1, 0, -7_888.0, 24_208.0),
            (2, 1, 0, 0, -6_766.0, 30_824.0),
            (1, 0, -1, 0, -5_163.0, -8_379.0),
            (1, 1, 0, 0, 4_987.0, -16_675.0),
            (2, -1, 1, 0, 4_036.0, -12_831.0),
        ];

        let mut sum_l = 0.0_f64;
        let mut sum_r = 0.0_f64;
        for &(cd, cm, cmp, cf, sl, sr) in lon_terms {
            let arg = f64::from(cd) * elong_d
                + f64::from(cm) * sun_anom_m
                + f64::from(cmp) * moon_anom_mp
                + f64::from(cf) * arg_lat_f;
            let mult = match cm.abs() {
                1 => ecc_e,
                2 => ecc_e2,
                _ => 1.0,
            };
            sum_l += mult * sl * arg.sin();
            sum_r += mult * sr * arg.cos();
        }

        // Principal latitude terms (Table 47.B, 1e-6 deg)
        let lat_terms: &[(i8, i8, i8, i8, f64)] = &[
            (0, 0, 0, 1, 5_128_122.0),
            (0, 0, 1, 1, 280_602.0),
            (0, 0, 1, -1, 277_693.0),
            (2, 0, 0, -1, 173_237.0),
            (2, 0, -1, 1, 55_413.0),
            (2, 0, -1, -1, 46_271.0),
            (2, 0, 0, 1, 32_573.0),
            (0, 0, 2, 1, 17_198.0),
            (2, 0, 1, -1, 9_266.0),
            (0, 0, 2, -1, 8_822.0),
            (2, -1, 0, -1, 8_216.0),
            (2, 0, -2, -1, 4_324.0),
            (2, 0, 1, 1, 4_200.0),
        ];

        let mut sum_b = 0.0_f64;
        for &(cd, cm, cmp, cf, sb) in lat_terms {
            let arg = f64::from(cd) * elong_d
                + f64::from(cm) * sun_anom_m
                + f64::from(cmp) * moon_anom_mp
                + f64::from(cf) * arg_lat_f;
            let mult = if cm.abs() == 1 { ecc_e } else { 1.0 };
            sum_b += mult * sb * arg.sin();
        }

        // Convert mean ecliptic of date longitude back to J2000 ecliptic (general precession)
        let precession_deg = 1.396_971_278 * centuries + 0.000_308_6 * t2;
        let lon_rad = deg_to_rad(l_prime + sum_l * 1e-6 - precession_deg);
        let lat_rad = deg_to_rad(sum_b * 1e-6);
        let dist_km = 385_000.56 + sum_r * 1e-3;

        let x_ecl = dist_km * lat_rad.cos() * lon_rad.cos();
        let y_ecl = dist_km * lat_rad.cos() * lon_rad.sin();
        let z_ecl = dist_km * lat_rad.sin();
        // Celestia ecliptic coordinate convention: (X, Y, Z) = (x_ecl, z_ecl, -y_ecl)
        DVec3::new(x_ecl, z_ecl, -y_ecl)
    }

    fn bounding_radius(&self) -> f64 {
        410_000.0
    }

    fn period(&self) -> f64 {
        27.321_661
    }
}

/// Convert a VSOP87 AU-valued orbit into kilometers for [`EclipseSearchParams`].
#[derive(Clone, Debug)]
pub struct AuToKmOrbit<O> {
    inner: O,
}

impl<O> AuToKmOrbit<O> {
    /// Wrap an AU-unit [`Orbit`] so positions are scaled to kilometers.
    #[must_use]
    pub const fn new(inner: O) -> Self {
        Self { inner }
    }
}

impl<O: Orbit> Orbit for AuToKmOrbit<O> {
    fn position_at_time(&self, tdb: f64) -> DVec3 {
        self.inner.position_at_time(tdb) * KM_PER_AU
    }

    fn bounding_radius(&self) -> f64 {
        self.inner.bounding_radius() * KM_PER_AU
    }

    fn period(&self) -> f64 {
        self.inner.period()
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::{Date, EARTH_RADIUS, SOLAR_RADIUS, utc_to_tdb};
    use alestia_ephem::vsop87;

    use super::*;

    #[test]
    fn predicts_2024_04_08_total_solar_eclipse_within_one_minute() -> Result<(), String> {
        let earth_vsop =
            vsop87::Vsop87Orbit::new(vsop87::Vsop87Body::Earth).map_err(|e| e.to_string())?;
        let moon = MeeusLunarOrbit;

        let params = EclipseSearchParams {
            planet_name: "Earth",
            moon_name: "Moon",
            star_radius_km: SOLAR_RADIUS,
            planet_radius_km: EARTH_RADIUS,
            moon_radius_km: 1737.4,
            planet_orbit: &earth_vsop,
            moon_orbit: &moon,
        };

        let start = Date::parse("2024-04-07T00:00:00Z")
            .ok_or("start date")?
            .to_julian_date();
        let end = Date::parse("2024-04-10T00:00:00Z")
            .ok_or("end date")?
            .to_julian_date();

        let eclipses = find_eclipses(&params, start, end, EclipseKind::Solar, 0.02);
        assert_eq!(eclipses.len(), 1);
        let ev = &eclipses[0];
        assert_eq!(ev.kind, EclipseKind::Solar);
        assert_eq!(ev.occulter, "Moon");
        assert_eq!(ev.receiver, "Earth");
        assert!(ev.umbral);
        assert!(ev.start_jd < ev.max_jd && ev.max_jd < ev.end_jd);

        // NASA Five Millennium Canon: greatest eclipse at 2024-04-08 18:17:16 UTC
        let nasa_date = Date::parse("2024-04-08T18:17:16Z").ok_or("nasa date")?;
        let nasa_tdb = utc_to_tdb(&nasa_date);
        let error_seconds = ((ev.max_jd - nasa_tdb) * 86_400.0).abs();
        assert!(
            error_seconds < 60.0,
            "2024-04-08 solar eclipse peak off by {error_seconds:.1} s (must be < 60 s)"
        );

        // Also verify lunar eclipse detection (2024-09-18 partial lunar eclipse, ~02:44 UTC)
        let l_start = Date::parse("2024-09-17T00:00:00Z")
            .ok_or("l_start")?
            .to_julian_date();
        let l_end = Date::parse("2024-09-19T00:00:00Z")
            .ok_or("l_end")?
            .to_julian_date();
        let lunar = find_eclipses(&params, l_start, l_end, EclipseKind::Lunar, 0.02);
        assert_eq!(lunar.len(), 1);
        assert_eq!(lunar[0].kind, EclipseKind::Lunar);
        assert!(lunar[0].umbral);
        Ok(())
    }
}
