//! HUD telemetry overlay formatter with `metric`/`imperial`, `K`/`C`/`F`, `ltr`/`rtl`,
//! and localization key lookup (`FR-042`, `NFR-006`, `US-S11-02`).

use std::collections::BTreeMap;

use alestia_astro::{KM_PER_AU, KM_PER_LY};
use alestia_core::{MeasurementSystem, TemperatureScale};
use alestia_util::LayoutDirection;

const MILES_PER_KM: f64 = 0.621_371_192_237_334;
const FEET_PER_KM: f64 = 3_280.839_895_013_123;

/// Localization string table supporting key lookup across LTR and RTL locales (`NFR-006`).
#[derive(Clone, Debug)]
pub struct LocalizationCatalog {
    locale: String,
    direction: LayoutDirection,
    strings: BTreeMap<String, String>,
}

impl LocalizationCatalog {
    /// Built-in English (`en`, LTR) HUD localization table.
    #[must_use]
    pub fn english() -> Self {
        let mut strings = BTreeMap::new();
        for (k, v) in [
            ("hud.distance", "Distance"),
            ("hud.radius", "Radius"),
            ("hud.temperature", "Temperature"),
            ("hud.speed", "Speed"),
            ("hud.time_rate", "Time Rate"),
            ("hud.paused", "Paused"),
            ("hud.fov", "FOV"),
            ("hud.fps", "FPS"),
        ] {
            strings.insert(String::from(k), String::from(v));
        }
        Self {
            locale: String::from("en"),
            direction: LayoutDirection::Ltr,
            strings,
        }
    }

    /// Built-in Arabic (`ar`, RTL) HUD localization table for RTL verification (`NFR-006`).
    #[must_use]
    pub fn arabic_rtl() -> Self {
        let mut strings = BTreeMap::new();
        for (k, v) in [
            ("hud.distance", "المسافة"),
            ("hud.radius", "نصف القطر"),
            ("hud.temperature", "الحرارة"),
            ("hud.speed", "السرعة"),
            ("hud.time_rate", "معدل الزمن"),
            ("hud.paused", "متوقف"),
            ("hud.fov", "مجال الرؤية"),
            ("hud.fps", "إطار/ث"),
        ] {
            strings.insert(String::from(k), String::from(v));
        }
        Self {
            locale: String::from("ar"),
            direction: LayoutDirection::Rtl,
            strings,
        }
    }

    /// Active locale code (e.g. `"en"`, `"ar"`).
    #[must_use]
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Effective text layout direction for this catalog.
    #[must_use]
    pub const fn direction(&self) -> LayoutDirection {
        self.direction
    }

    /// Look up a localized HUD label by key, falling back to `key` if absent.
    #[must_use]
    pub fn tr<'a>(&'a self, key: &'a str) -> &'a str {
        self.strings.get(key).map_or(key, String::as_str)
    }
}

/// Telemetry data displayed in the HUD overlay corners.
#[derive(Clone, Debug, PartialEq)]
pub struct HudTelemetry {
    /// Selected object display name.
    pub target_name: String,
    /// Distance from observer to target in km.
    pub distance_km: f64,
    /// Target physical radius in km.
    pub radius_km: f64,
    /// Optional target equilibrium/effective temperature in Kelvin.
    pub temperature_k: Option<f64>,
    /// Observer speed in km/s.
    pub speed_km_s: f64,
    /// Formatted UTC clock string.
    pub utc_clock: String,
    /// Simulation time scale multiplier.
    pub time_scale: f64,
    /// Whether simulation clock is paused.
    pub paused: bool,
    /// Vertical field of view in degrees.
    pub fov_deg: f32,
    /// Smoothed frames per second.
    pub fps: f32,
    /// Verbosity level (`0` = hidden, `1` = terse, `2` = standard, `3` = detailed).
    pub verbosity: u8,
}

/// Formatted four-corner HUD overlay blocks honoring `LayoutDirection` (`Ltr` / `Rtl`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudOverlay {
    /// Effective layout direction (`Ltr` or `Rtl`).
    pub direction: LayoutDirection,
    /// Lines rendered in the top-left corner (target info in LTR; clock/rate in RTL).
    pub top_left: Vec<String>,
    /// Lines rendered in the top-right corner (clock/rate in LTR; target info in RTL).
    pub top_right: Vec<String>,
    /// Lines rendered in the bottom-left corner (speed/FPS in LTR; FOV in RTL).
    pub bottom_left: Vec<String>,
    /// Lines rendered in the bottom-right corner (FOV in LTR; speed/FPS in RTL).
    pub bottom_right: Vec<String>,
}

/// Format a distance in km using either `Metric` (`m`/`km`/`AU`/`ly`) or `Imperial` (`ft`/`mi`/`AU`/`ly`).
#[must_use]
pub fn format_distance(distance_km: f64, system: MeasurementSystem) -> String {
    let d = distance_km.abs();
    if d >= KM_PER_LY * 0.1 {
        return format!("{:.3} ly", d / KM_PER_LY);
    }
    if d >= KM_PER_AU * 0.1 {
        return format!("{:.3} AU", d / KM_PER_AU);
    }
    match system {
        MeasurementSystem::Metric => {
            if d < 1.0 {
                format!("{:.1} m", d * 1000.0)
            } else {
                format!("{d:.1} km")
            }
        }
        MeasurementSystem::Imperial => {
            let miles = d * MILES_PER_KM;
            if miles < 1.0 {
                format!("{:.1} ft", d * FEET_PER_KM)
            } else {
                format!("{miles:.1} mi")
            }
        }
    }
}

/// Format a velocity in km/s using either `Metric` (`m/s`, `km/s`, `c`) or `Imperial` (`ft/s`, `mi/s`, `c`).
#[must_use]
pub fn format_speed(speed_km_s: f64, system: MeasurementSystem) -> String {
    const C_KM_S: f64 = 299_792.458;
    let s = speed_km_s.abs();
    if s >= C_KM_S * 0.01 {
        return format!("{:.3} c", s / C_KM_S);
    }
    match system {
        MeasurementSystem::Metric => {
            if s < 1.0 {
                format!("{:.1} m/s", s * 1000.0)
            } else {
                format!("{s:.2} km/s")
            }
        }
        MeasurementSystem::Imperial => {
            let mi_s = s * MILES_PER_KM;
            if mi_s < 1.0 {
                format!("{:.1} ft/s", s * FEET_PER_KM)
            } else {
                format!("{mi_s:.2} mi/s")
            }
        }
    }
}

/// Format a temperature given in Kelvin using `Kelvin`, `Celsius`, or `Fahrenheit`.
#[must_use]
pub fn format_temperature(kelvin: f64, scale: TemperatureScale) -> String {
    match scale {
        TemperatureScale::Kelvin => format!("{kelvin:.1} K"),
        TemperatureScale::Celsius => format!("{:.1} °C", kelvin - 273.15),
        TemperatureScale::Fahrenheit => format!("{:.1} °F", (kelvin - 273.15) * 9.0 / 5.0 + 32.0),
    }
}

/// Format complete four-corner HUD telemetry lines honoring units, temperature scale,
/// verbosity (`0..=3`), localization catalog, and LTR/RTL mirroring (`US-S11-02`, `NFR-006`).
#[must_use]
pub fn format_hud_overlay(
    telemetry: &HudTelemetry,
    system: MeasurementSystem,
    temp_scale: TemperatureScale,
    direction: LayoutDirection,
    catalog: &LocalizationCatalog,
) -> HudOverlay {
    if telemetry.verbosity == 0 {
        return HudOverlay {
            direction,
            top_left: Vec::new(),
            top_right: Vec::new(),
            bottom_left: Vec::new(),
            bottom_right: Vec::new(),
        };
    }

    let mut target_lines = vec![telemetry.target_name.clone()];
    target_lines.push(format!(
        "{}: {}",
        catalog.tr("hud.distance"),
        format_distance(telemetry.distance_km, system)
    ));
    if telemetry.verbosity >= 2 {
        target_lines.push(format!(
            "{}: {}",
            catalog.tr("hud.radius"),
            format_distance(telemetry.radius_km, system)
        ));
    }
    if telemetry.verbosity >= 3
        && let Some(temp_k) = telemetry.temperature_k
    {
        target_lines.push(format!(
            "{}: {}",
            catalog.tr("hud.temperature"),
            format_temperature(temp_k, temp_scale)
        ));
    }

    let rate_str = if telemetry.paused {
        catalog.tr("hud.paused").to_owned()
    } else {
        format!(
            "{}: {:.1}x",
            catalog.tr("hud.time_rate"),
            telemetry.time_scale
        )
    };
    let clock_lines = vec![telemetry.utc_clock.clone(), rate_str];

    let speed_lines = vec![
        format!(
            "{}: {}",
            catalog.tr("hud.speed"),
            format_speed(telemetry.speed_km_s, system)
        ),
        format!("{}: {:.1}", catalog.tr("hud.fps"), telemetry.fps),
    ];
    let fov_lines = vec![format!(
        "{}: {:.1}°",
        catalog.tr("hud.fov"),
        telemetry.fov_deg
    )];

    match direction {
        LayoutDirection::Ltr => HudOverlay {
            direction,
            top_left: target_lines,
            top_right: clock_lines,
            bottom_left: speed_lines,
            bottom_right: fov_lines,
        },
        LayoutDirection::Rtl => HudOverlay {
            direction,
            top_left: clock_lines,
            top_right: target_lines,
            bottom_left: fov_lines,
            bottom_right: speed_lines,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_formatter_covers_all_unit_temperature_and_ltr_rtl_combinations() {
        let telemetry = HudTelemetry {
            target_name: String::from("Earth"),
            distance_km: 12_500.0,
            radius_km: 6378.137,
            temperature_k: Some(288.15),
            speed_km_s: 7.66,
            utc_clock: String::from("2026-12-09 12:00:00 UTC"),
            time_scale: 1.0,
            paused: false,
            fov_deg: 45.0,
            fps: 60.0,
            verbosity: 3,
        };

        let en = LocalizationCatalog::english();
        let ar = LocalizationCatalog::arabic_rtl();

        for system in [MeasurementSystem::Metric, MeasurementSystem::Imperial] {
            for temp in [
                TemperatureScale::Kelvin,
                TemperatureScale::Celsius,
                TemperatureScale::Fahrenheit,
            ] {
                for (dir, cat) in [(LayoutDirection::Ltr, &en), (LayoutDirection::Rtl, &ar)] {
                    let hud = format_hud_overlay(&telemetry, system, temp, dir, cat);
                    assert_eq!(hud.direction, dir);

                    let target_block = if dir == LayoutDirection::Ltr {
                        &hud.top_left
                    } else {
                        &hud.top_right
                    };
                    assert_eq!(target_block.len(), 4);
                    let dist_line = &target_block[1];
                    match system {
                        MeasurementSystem::Metric => assert!(dist_line.contains("km")),
                        MeasurementSystem::Imperial => assert!(dist_line.contains("mi")),
                    }
                    let temp_line = &target_block[3];
                    match temp {
                        TemperatureScale::Kelvin => {
                            assert!(temp_line.contains("288.1 K") || temp_line.contains("288.2 K"));
                        }
                        TemperatureScale::Celsius => assert!(temp_line.contains("15.0 °C")),
                        TemperatureScale::Fahrenheit => assert!(temp_line.contains("59.0 °F")),
                    }
                }
            }
        }

        // Verbosity 0 hides all HUD blocks.
        let mut hidden = telemetry;
        hidden.verbosity = 0;
        let empty = format_hud_overlay(
            &hidden,
            MeasurementSystem::Metric,
            TemperatureScale::Kelvin,
            LayoutDirection::Ltr,
            &en,
        );
        assert!(empty.top_left.is_empty() && empty.top_right.is_empty());
    }
}
