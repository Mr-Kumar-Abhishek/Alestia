//! Unit-aware property extraction helpers over [`AssociativeArray`].
//!
//! Converts `<unit>` annotations parsed from `.stc`, `.ssc`, and `.dsc` blocks using
//! [`alestia_astro::units`] scale factors.

use alestia_astro::{
    AngleUnit, Date, LengthUnit, MassUnit, TimeUnit, angle_scale, length_scale, mass_scale,
    time_scale,
};
use alestia_util::{AssociativeArray, Value};

/// Parse a Celestia length unit name (e.g. `"km"`, `"AU"`, `"ly"`, `"pc"`, `"rE"`).
#[must_use]
pub fn parse_length_unit(token: &str) -> Option<LengthUnit> {
    match token {
        "km" => Some(LengthUnit::Kilometer),
        "m" => Some(LengthUnit::Meter),
        "cm" => Some(LengthUnit::Centimeter),
        "rE" => Some(LengthUnit::EarthRadius),
        "rJ" => Some(LengthUnit::JupiterRadius),
        "rS" => Some(LengthUnit::SolarRadius),
        "AU" | "au" => Some(LengthUnit::AstronomicalUnit),
        "ly" => Some(LengthUnit::LightYear),
        "pc" => Some(LengthUnit::Parsec),
        "kpc" => Some(LengthUnit::Kiloparsec),
        "Mpc" => Some(LengthUnit::Megaparsec),
        _ => None,
    }
}

/// Parse a Celestia angle unit name (e.g. `"deg"`, `"rad"`, `"h"`, `"arcmin"`, `"arcsec"`, `"mas"`).
#[must_use]
pub fn parse_angle_unit(token: &str) -> Option<AngleUnit> {
    match token {
        "mas" => Some(AngleUnit::Milliarcsecond),
        "arcsec" => Some(AngleUnit::Arcsecond),
        "arcmin" => Some(AngleUnit::Arcminute),
        "deg" => Some(AngleUnit::Degree),
        "h" => Some(AngleUnit::Hour),
        "rad" => Some(AngleUnit::Radian),
        _ => None,
    }
}

/// Parse a Celestia time unit name (e.g. `"s"`, `"m"`, `"h"`, `"d"`, `"y"`).
#[must_use]
pub fn parse_time_unit(token: &str) -> Option<TimeUnit> {
    match token {
        "s" => Some(TimeUnit::Second),
        "m" => Some(TimeUnit::Minute),
        "h" => Some(TimeUnit::Hour),
        "d" => Some(TimeUnit::Day),
        "y" => Some(TimeUnit::JulianYear),
        _ => None,
    }
}

/// Parse a Celestia mass unit name (e.g. `"kg"`, `"mE"`, `"mJ"`).
#[must_use]
pub fn parse_mass_unit(token: &str) -> Option<MassUnit> {
    match token {
        "kg" => Some(MassUnit::Kilogram),
        "mE" => Some(MassUnit::EarthMass),
        "mJ" => Some(MassUnit::JupiterMass),
        _ => None,
    }
}

fn length_multiplier(hash: &AssociativeArray, key: &str, default_scale_km: f64) -> f64 {
    if let Some(units) = hash.get_units(key) {
        for token in units {
            if let Some(unit) = parse_length_unit(token)
                && let Some(scale_km) = length_scale(unit)
            {
                return scale_km / default_scale_km;
            }
        }
    }
    1.0
}

fn angle_multiplier(hash: &AssociativeArray, key: &str, default_scale_deg: f64) -> f64 {
    if let Some(units) = hash.get_units(key) {
        for token in units {
            if let Some(unit) = parse_angle_unit(token)
                && let Some(scale_deg) = angle_scale(unit)
            {
                return scale_deg / default_scale_deg;
            }
        }
    }
    1.0
}

fn time_multiplier(hash: &AssociativeArray, key: &str, default_scale_days: f64) -> f64 {
    if let Some(units) = hash.get_units(key) {
        for token in units {
            if let Some(unit) = parse_time_unit(token)
                && let Some(scale_days) = time_scale(unit)
            {
                return scale_days / default_scale_days;
            }
        }
    }
    1.0
}

fn mass_multiplier(hash: &AssociativeArray, key: &str, default_scale_earth: f64) -> f64 {
    if let Some(units) = hash.get_units(key) {
        for token in units {
            if let Some(unit) = parse_mass_unit(token)
                && let Some(scale_earth) = mass_scale(unit)
            {
                return scale_earth / default_scale_earth;
            }
        }
    }
    1.0
}

/// Extract a length property expressed in multiples of `output_scale_km`
/// (e.g. `1.0` for km, `KM_PER_AU` for AU, `KM_PER_LY` for light-years).
///
/// When no `<unit>` annotation is present, the raw numeric value is assumed to already be
/// in `default_input_scale_km` units.
#[must_use]
pub fn get_length(
    hash: &AssociativeArray,
    key: &str,
    output_scale_km: f64,
    default_input_scale_km: f64,
) -> Option<f64> {
    let raw = hash.get_number(key)?;
    if hash.get_units(key).is_some() {
        Some(raw * length_multiplier(hash, key, output_scale_km))
    } else {
        Some(raw * (default_input_scale_km / output_scale_km))
    }
}

/// Extract a 3-element length vector scaled into `output_scale_km` units.
#[must_use]
pub fn get_length_vec3(
    hash: &AssociativeArray,
    key: &str,
    output_scale_km: f64,
    default_input_scale_km: f64,
) -> Option<[f64; 3]> {
    let raw = hash.get_vec3(key)?;
    let mult = if hash.get_units(key).is_some() {
        length_multiplier(hash, key, output_scale_km)
    } else {
        default_input_scale_km / output_scale_km
    };
    Some([raw[0] * mult, raw[1] * mult, raw[2] * mult])
}

/// Extract an angle property expressed in multiples of `output_scale_deg`
/// (e.g. `1.0` for degrees, `DEG_PER_HRA` for hours of right ascension).
#[must_use]
pub fn get_angle(
    hash: &AssociativeArray,
    key: &str,
    output_scale_deg: f64,
    default_input_scale_deg: f64,
) -> Option<f64> {
    let raw = hash.get_number(key)?;
    if hash.get_units(key).is_some() {
        Some(raw * angle_multiplier(hash, key, output_scale_deg))
    } else {
        Some(raw * (default_input_scale_deg / output_scale_deg))
    }
}

/// Extract a time duration expressed in multiples of `output_scale_days`.
#[must_use]
pub fn get_time(
    hash: &AssociativeArray,
    key: &str,
    output_scale_days: f64,
    default_input_scale_days: f64,
) -> Option<f64> {
    let raw = hash.get_number(key)?;
    if hash.get_units(key).is_some() {
        Some(raw * time_multiplier(hash, key, output_scale_days))
    } else {
        Some(raw * (default_input_scale_days / output_scale_days))
    }
}

/// Extract a mass value expressed in multiples of `output_scale_earth_masses`.
#[must_use]
pub fn get_mass(
    hash: &AssociativeArray,
    key: &str,
    output_scale_earth: f64,
    default_input_scale_earth: f64,
) -> Option<f64> {
    let raw = hash.get_number(key)?;
    if hash.get_units(key).is_some() {
        Some(raw * mass_multiplier(hash, key, output_scale_earth))
    } else {
        Some(raw * (default_input_scale_earth / output_scale_earth))
    }
}

/// Extract a Julian Date from either a numeric JD literal or an ISO date string.
#[must_use]
pub fn get_julian_date(hash: &AssociativeArray, key: &str) -> Option<f64> {
    match hash.get(key)? {
        Value::Number(jd) if jd.is_finite() => Some(*jd),
        Value::String(text) => Date::parse(text).map(|d| d.to_julian_date()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::{DAYS_PER_YEAR, DEG_PER_HRA, J2000, KM_PER_AU, KM_PER_LY, LY_PER_PARSEC};
    use alestia_util::Parser;

    use super::*;

    #[test]
    fn converts_annotated_and_default_units() -> Result<(), String> {
        let src = r#"{
            Distance <pc> 10.0
            SemiMajorAxis <AU> 2.0
            RA <h> 6.0
            Dec 45.0
            Period <y> 1.0
            Mass <mE> 5.0
            Epoch "2000-01-01T12:00:00Z"
            Beginning 2451545.0
        }"#;
        let mut parser = Parser::from_str(src);
        let hash = parser.read_hash().map_err(|e| e.to_string())?;

        let dist_ly = get_length(&hash, "Distance", KM_PER_LY, KM_PER_LY).ok_or("Distance")?;
        assert!((dist_ly - 10.0 * LY_PER_PARSEC).abs() < 1e-9);

        let sma_km = get_length(&hash, "SemiMajorAxis", 1.0, 1.0).ok_or("SemiMajorAxis")?;
        assert!((sma_km - 2.0 * KM_PER_AU).abs() < 1e-6);

        let ra_hours = get_angle(&hash, "RA", DEG_PER_HRA, 1.0).ok_or("RA")?;
        assert!((ra_hours - 6.0).abs() < 1e-12);

        let dec_deg = get_angle(&hash, "Dec", 1.0, 1.0).ok_or("Dec")?;
        assert!((dec_deg - 45.0).abs() < 1e-12);

        let period_days = get_time(&hash, "Period", 1.0, 1.0).ok_or("Period")?;
        assert!((period_days - DAYS_PER_YEAR).abs() < 1e-12);

        let mass_earth = get_mass(&hash, "Mass", 1.0, 1.0).ok_or("Mass")?;
        assert!((mass_earth - 5.0).abs() < 1e-12);

        let epoch = get_julian_date(&hash, "Epoch").ok_or("Epoch")?;
        assert!((epoch - J2000).abs() < 1e-12);

        let begin = get_julian_date(&hash, "Beginning").ok_or("Beginning")?;
        assert!((begin - J2000).abs() < 1e-12);
        Ok(())
    }
}
