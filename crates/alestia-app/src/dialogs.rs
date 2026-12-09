//! Eclipse/Event Finder, Go To Object, and Set Time desktop dialogs (`FR-043`, `US-S11-04`).

use alestia_astro::{Date, EARTH_RADIUS, SOLAR_RADIUS, utc_to_tdb};
use alestia_core::{
    EclipseEvent, EclipseKind, EclipseSearchParams, MeeusLunarOrbit, find_eclipses,
};
use alestia_engine::{Simulation, UniversalCoord};
use alestia_ephem::vsop87::{Vsop87Body, Vsop87Orbit};
use glam::DVec3;

/// Desktop Eclipse/Event Finder dialog state (`US-S11-04`, `FR-043`).
#[derive(Clone, Debug)]
pub struct EclipseFinderDialog {
    /// Selected eclipse type (`Solar` or `Lunar`).
    pub kind: EclipseKind,
    /// Inclusive UTC start date string (ISO-8601).
    pub from_utc: String,
    /// Inclusive UTC end date string (ISO-8601).
    pub to_utc: String,
    /// Computed eclipse results.
    pub results: Vec<EclipseEvent>,
    /// Currently selected row index in `results`.
    pub selected_index: Option<usize>,
}

impl Default for EclipseFinderDialog {
    fn default() -> Self {
        Self {
            kind: EclipseKind::Solar,
            from_utc: String::from("2024-04-07T00:00:00Z"),
            to_utc: String::from("2024-04-10T00:00:00Z"),
            results: Vec::new(),
            selected_index: None,
        }
    }
}

impl EclipseFinderDialog {
    /// Execute an Earth-Moon eclipse search using `alestia_core::find_eclipses` and
    /// populate [`Self::results`].
    ///
    /// # Errors
    /// Returns an error string if the date range is malformed or VSOP87 initialization fails.
    pub fn run_earth_moon_search(&mut self) -> Result<usize, String> {
        let start = Date::parse(&self.from_utc)
            .ok_or_else(|| format!("invalid start UTC date '{}'", self.from_utc))?
            .to_julian_date();
        let end = Date::parse(&self.to_utc)
            .ok_or_else(|| format!("invalid end UTC date '{}'", self.to_utc))?
            .to_julian_date();
        if end <= start {
            return Err(String::from("end date must be strictly after start date"));
        }

        let earth_orbit = Vsop87Orbit::new(Vsop87Body::Earth).map_err(|e| e.to_string())?;
        let moon_orbit = MeeusLunarOrbit;
        let params = EclipseSearchParams {
            planet_name: "Earth",
            moon_name: "Moon",
            star_radius_km: SOLAR_RADIUS,
            planet_radius_km: EARTH_RADIUS,
            moon_radius_km: 1737.4,
            planet_orbit: &earth_orbit,
            moon_orbit: &moon_orbit,
        };

        self.results = find_eclipses(&params, start, end, self.kind, 0.02);
        self.selected_index = (!self.results.is_empty()).then_some(0);
        Ok(self.results.len())
    }

    /// Jump `simulation` directly to the greatest-eclipse midpoint (`max_jd`) of
    /// `self.results[index]`, returning the jumped Julian Date.
    pub fn jump_to_eclipse(&mut self, index: usize, simulation: &mut Simulation) -> Option<f64> {
        let ev = self.results.get(index)?;
        self.selected_index = Some(index);
        simulation.set_time_jd(ev.max_jd);
        Some(ev.max_jd)
    }
}

/// Go To Object dialog state (`US-S11-04`, `FR-043`).
#[derive(Clone, Debug, PartialEq)]
pub struct GotoObjectDialog {
    /// Target object name or path.
    pub object_name: String,
    /// Planetographic longitude in degrees.
    pub longitude_deg: f64,
    /// Planetographic latitude in degrees.
    pub latitude_deg: f64,
    /// Arrival distance from object center in km.
    pub distance_km: f64,
    /// Smooth transition duration in seconds.
    pub duration_s: f64,
}

impl Default for GotoObjectDialog {
    fn default() -> Self {
        Self {
            object_name: String::from("Sol/Earth"),
            longitude_deg: 0.0,
            latitude_deg: 0.0,
            distance_km: 25_000.0,
            duration_s: 5.0,
        }
    }
}

impl GotoObjectDialog {
    /// Apply this dialog's longitude/latitude/distance target to `simulation`.
    pub fn apply(&self, target_pos: UniversalCoord, simulation: &mut Simulation) {
        let lon = self.longitude_deg.to_radians();
        let lat = self.latitude_deg.to_radians();
        let dir = DVec3::new(lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin());
        let dest = target_pos.offset_km(dir * self.distance_km.max(1.0));
        let orient = simulation.observer().orientation();
        simulation
            .observer_mut()
            .start_goto(dest, orient, self.duration_s.max(0.0));
    }
}

/// Set Time dialog state (`US-S11-04`, `FR-043`).
#[derive(Clone, Debug, PartialEq)]
pub struct SetTimeDialog {
    /// ISO-8601 UTC date string (e.g. `"2024-04-08T18:17:16Z"`).
    pub utc_input: String,
    /// Optional Julian Date override when editing in JD mode.
    pub jd_input: Option<f64>,
    /// Desired simulation time scale.
    pub time_scale: f64,
}

impl Default for SetTimeDialog {
    fn default() -> Self {
        Self {
            utc_input: String::from("2000-01-01T12:00:00Z"),
            jd_input: None,
            time_scale: 1.0,
        }
    }
}

impl SetTimeDialog {
    /// Validate and apply the configured time and rate to `simulation`.
    ///
    /// # Errors
    /// Returns an error message if neither a valid JD nor a valid ISO-8601 UTC date is provided.
    pub fn apply(&self, simulation: &mut Simulation) -> Result<f64, String> {
        let jd = if let Some(explicit_jd) = self.jd_input {
            if !explicit_jd.is_finite() {
                return Err(String::from("Julian Date must be finite"));
            }
            explicit_jd
        } else {
            let date = Date::parse(&self.utc_input)
                .ok_or_else(|| format!("invalid UTC date '{}'", self.utc_input))?;
            utc_to_tdb(&date)
        };
        simulation.set_time_jd(jd);
        simulation.set_time_scale(self.time_scale);
        Ok(jd)
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::J2000;

    use super::*;

    #[test]
    fn eclipse_finder_dialog_finds_2024_solar_eclipse_and_jumps_simulation_to_midpoint()
    -> Result<(), String> {
        let mut sim = Simulation::new(J2000);
        let mut dialog = EclipseFinderDialog::default();
        let count = dialog.run_earth_moon_search()?;
        assert_eq!(count, 1);

        let jumped_jd = dialog
            .jump_to_eclipse(0, &mut sim)
            .ok_or("eclipse midpoint jump failed")?;
        assert!((sim.time_jd() - jumped_jd).abs() < 1.0e-9);

        let nasa = Date::parse("2024-04-08T18:17:16Z").ok_or("nasa date")?;
        let err_s = ((sim.time_jd() - utc_to_tdb(&nasa)) * 86_400.0).abs();
        assert!(err_s < 60.0);
        Ok(())
    }

    #[test]
    fn goto_and_set_time_dialogs_update_simulation_state() -> Result<(), String> {
        let mut sim = Simulation::new(J2000);
        let time_dlg = SetTimeDialog {
            utc_input: String::from("2026-12-09T12:00:00Z"),
            jd_input: None,
            time_scale: 100.0,
        };
        let jd = time_dlg.apply(&mut sim)?;
        assert!(jd > J2000);
        assert!((sim.time_scale() - 100.0).abs() < 1.0e-6);

        let goto_dlg = GotoObjectDialog {
            object_name: String::from("Sol/Earth"),
            longitude_deg: 77.2,
            latitude_deg: 28.6,
            distance_km: 15_000.0,
            duration_s: 2.0,
        };
        let earth = UniversalCoord::from_au(DVec3::new(1.0, 0.0, 0.0));
        goto_dlg.apply(earth, &mut sim);
        assert!(sim.observer().is_traveling());
        sim.tick(2.0);
        assert!(!sim.observer().is_traveling());
        let dist = sim.observer().position().distance_km(earth);
        assert!((dist - 15_000.0).abs() < 1.0);
        Ok(())
    }
}
