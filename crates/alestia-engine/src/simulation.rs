//! Headless [`Simulation`], [`Observer`], and smooth `Goto`/SLERP camera journeys (`FR-028`).

use alestia_astro::{J2000, SECONDS_PER_DAY, SPEED_OF_LIGHT};
use alestia_math::{DQuat, DVec3};

use crate::frame::{CoordinateSystem, ObserverFrame};
use crate::selection::Selection;
use crate::universal_coord::UniversalCoord;

/// Maximum magnitude of simulation time scale (`±1e15x`, matching `FR-028`).
pub const MAX_TIME_SCALE: f64 = 1.0e15;

/// Smooth `Goto` camera transition parameters using cubic ease-in-out + quaternion SLERP.
#[derive(Clone, Debug, PartialEq)]
pub struct JourneyParams {
    /// Starting universal position.
    pub from_position: UniversalCoord,
    /// Destination universal position.
    pub to_position: UniversalCoord,
    /// Starting universal orientation.
    pub from_orientation: DQuat,
    /// Destination universal orientation.
    pub to_orientation: DQuat,
    /// Total journey duration in real seconds (`> 0`).
    pub duration_secs: f64,
    /// Elapsed real seconds since journey start.
    pub elapsed_secs: f64,
}

impl JourneyParams {
    /// Normalized progress `t in [0, 1]`.
    #[must_use]
    pub fn progress(&self) -> f64 {
        if self.duration_secs <= 0.0 {
            1.0
        } else {
            (self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0)
        }
    }

    /// Return `true` once the transition has reached its destination.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.elapsed_secs >= self.duration_secs
    }
}

/// Camera / observer state in universal coordinates with reference-frame tracking (`FR-028`).
#[derive(Clone, Debug)]
pub struct Observer {
    position: UniversalCoord,
    orientation: DQuat,
    fov_rad: f32,
    frame: ObserverFrame,
    journey: Option<JourneyParams>,
}

impl Default for Observer {
    fn default() -> Self {
        Self::new()
    }
}

impl Observer {
    /// Create a default observer at the origin with 45° vertical FOV.
    #[must_use]
    pub fn new() -> Self {
        Self {
            position: UniversalCoord::ZERO,
            orientation: DQuat::IDENTITY,
            fov_rad: 45.0_f32.to_radians(),
            frame: ObserverFrame::universal(),
            journey: None,
        }
    }

    /// Current observer position in universal coordinates.
    #[must_use]
    pub const fn position(&self) -> UniversalCoord {
        self.position
    }

    /// Set observer position in universal coordinates, cancelling any active journey.
    pub fn set_position(&mut self, position: UniversalCoord) {
        self.position = position;
        self.journey = None;
    }

    /// Current observer orientation quaternion in universal J2000 space.
    #[must_use]
    pub const fn orientation(&self) -> DQuat {
        self.orientation
    }

    /// Set observer orientation quaternion (normalized).
    pub fn set_orientation(&mut self, orientation: DQuat) {
        self.orientation = orientation.normalize();
    }

    /// Vertical field of view in radians.
    #[must_use]
    pub const fn fov_rad(&self) -> f32 {
        self.fov_rad
    }

    /// Set vertical field of view in radians (clamped to `[0.001°, 170°]`).
    pub fn set_fov_rad(&mut self, fov_rad: f32) {
        let min_fov = 0.001_f32.to_radians();
        let max_fov = 170.0_f32.to_radians();
        self.fov_rad = fov_rad.clamp(min_fov, max_fov);
    }

    /// Borrow the active [`ObserverFrame`].
    #[must_use]
    pub const fn frame(&self) -> &ObserverFrame {
        &self.frame
    }

    /// Active coordinate system mode.
    #[must_use]
    pub const fn coordinate_system(&self) -> CoordinateSystem {
        self.frame.coord_sys
    }

    /// Switch to `Follow` (ecliptic) mode around `target_name` at `target_pos`.
    pub fn follow(&mut self, target_name: impl Into<String>, target_pos: UniversalCoord) {
        self.frame = ObserverFrame::ecliptic(target_name, target_pos);
    }

    /// Switch to `SyncOrbit` (`BodyFixed`) mode around a rotating body.
    pub fn sync_orbit(
        &mut self,
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        body_orientation: DQuat,
    ) {
        self.frame = ObserverFrame::body_fixed(target_name, target_pos, body_orientation);
    }

    /// Switch to `Chase` mode aligned with the target's velocity vector.
    pub fn chase(
        &mut self,
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        velocity_km_s: DVec3,
    ) {
        self.frame = ObserverFrame::chase(target_name, target_pos, velocity_km_s, DVec3::Y);
    }

    /// Switch to `PhaseLock` mode between `target_name` and `reference_name`.
    pub fn phase_lock(
        &mut self,
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        reference_name: impl Into<String>,
        ref_pos: UniversalCoord,
    ) {
        self.frame =
            ObserverFrame::phase_lock(target_name, target_pos, reference_name, ref_pos, DVec3::Y);
    }

    /// Return to free-flight [`CoordinateSystem::Universal`] frame.
    pub fn set_free_flight(&mut self) {
        self.frame = ObserverFrame::universal();
    }

    /// Begin a smooth `Goto` transition to `target_pos` and `target_orientation` over `duration_secs`.
    pub fn start_goto(
        &mut self,
        target_pos: UniversalCoord,
        target_orientation: DQuat,
        duration_secs: f64,
    ) {
        let target_q = target_orientation.normalize();
        if duration_secs <= 0.0 {
            self.position = target_pos;
            self.orientation = target_q;
            self.journey = None;
            return;
        }
        self.journey = Some(JourneyParams {
            from_position: self.position,
            to_position: target_pos,
            from_orientation: self.orientation,
            to_orientation: target_q,
            duration_secs,
            elapsed_secs: 0.0,
        });
    }

    /// Return `true` while a `Goto` transition is in progress.
    #[must_use]
    pub const fn is_traveling(&self) -> bool {
        self.journey.is_some()
    }

    /// Cancel an active `Goto` journey, keeping the current interpolated pose.
    pub fn cancel_goto(&mut self) {
        self.journey = None;
    }

    /// Advance any active `Goto` journey by `dt_real_secs`.
    pub fn tick(&mut self, dt_real_secs: f64) {
        let Some(journey) = self.journey.as_mut() else {
            return;
        };
        if dt_real_secs > 0.0 && dt_real_secs.is_finite() {
            journey.elapsed_secs += dt_real_secs;
        }
        let t = journey.progress();
        // Smoothstep S-curve: 3t^2 - 2t^3
        let smooth = t * t * (3.0 - 2.0 * t);
        self.position = journey.from_position.lerp(journey.to_position, smooth);
        self.orientation = journey
            .from_orientation
            .slerp(journey.to_orientation, smooth)
            .normalize();

        if journey.is_complete() {
            self.position = journey.to_position;
            self.orientation = journey.to_orientation;
            self.journey = None;
        }
    }
}

/// Simulation clock and toggle flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimulationFlags {
    /// Pause simulation time progression (`Space`).
    pub paused: bool,
    /// Enable finite-speed-of-light delay correction (`-`).
    pub light_time_delay: bool,
}

impl Default for SimulationFlags {
    fn default() -> Self {
        Self {
            paused: false,
            light_time_delay: false,
        }
    }
}

/// Deterministic headless astronomical simulation controller (`FR-028`).
#[derive(Clone, Debug)]
pub struct Simulation {
    tdb_jd: f64,
    time_scale: f64,
    flags: SimulationFlags,
    observer: Observer,
    selection: Selection,
    faintest_visible_mag: f32,
    render_flags: u64,
}

impl Default for Simulation {
    fn default() -> Self {
        Self::new(J2000)
    }
}

impl Simulation {
    /// Create a new [`Simulation`] initialized at Julian Date `tdb_jd` (TDB) with `1.0x` rate.
    #[must_use]
    pub fn new(tdb_jd: f64) -> Self {
        Self {
            tdb_jd,
            time_scale: 1.0,
            flags: SimulationFlags::default(),
            observer: Observer::new(),
            selection: Selection::Empty,
            faintest_visible_mag: 6.0,
            render_flags: 0,
        }
    }

    /// Current simulation epoch in Julian Date (TDB).
    #[must_use]
    pub const fn time_jd(&self) -> f64 {
        self.tdb_jd
    }

    /// Set the simulation epoch in Julian Date (TDB).
    pub const fn set_time_jd(&mut self, tdb_jd: f64) {
        self.tdb_jd = tdb_jd;
    }

    /// Current time-rate multiplier (clamped to `[-1e15, +1e15]`).
    #[must_use]
    pub const fn time_scale(&self) -> f64 {
        self.time_scale
    }

    /// Set the time-rate multiplier, clamped to `[-1e15, +1e15]`.
    pub fn set_time_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.time_scale = scale.clamp(-MAX_TIME_SCALE, MAX_TIME_SCALE);
        }
    }

    /// Reverse the direction of time (`time_scale = -time_scale`).
    pub const fn reverse_time(&mut self) {
        self.time_scale = -self.time_scale;
    }

    /// Return `true` if simulation time is paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.flags.paused
    }

    /// Set the paused state.
    pub const fn set_paused(&mut self, paused: bool) {
        self.flags.paused = paused;
    }

    /// Return `true` when light-time delay compensation is enabled.
    #[must_use]
    pub const fn light_time_delay_enabled(&self) -> bool {
        self.flags.light_time_delay
    }

    /// Toggle light-time delay compensation.
    pub const fn set_light_time_delay(&mut self, enabled: bool) {
        self.flags.light_time_delay = enabled;
    }

    /// Compute light-travel time in seconds for `distance_km`.
    #[must_use]
    pub fn light_time_seconds(distance_km: f64) -> f64 {
        distance_km.max(0.0) / SPEED_OF_LIGHT
    }

    /// Effective observation epoch for a target at `distance_km` (accounts for light-time delay).
    #[must_use]
    pub fn effective_target_time_jd(&self, distance_km: f64) -> f64 {
        if self.flags.light_time_delay {
            self.tdb_jd - Self::light_time_seconds(distance_km) / SECONDS_PER_DAY
        } else {
            self.tdb_jd
        }
    }

    /// Borrow the active [`Observer`].
    #[must_use]
    pub const fn observer(&self) -> &Observer {
        &self.observer
    }

    /// Mutably borrow the active [`Observer`].
    pub const fn observer_mut(&mut self) -> &mut Observer {
        &mut self.observer
    }

    /// Borrow the active [`Selection`].
    #[must_use]
    pub const fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Set the active [`Selection`].
    pub fn set_selection(&mut self, selection: Selection) {
        self.selection = selection;
    }

    /// Limiting visible star magnitude.
    #[must_use]
    pub const fn faintest_visible_mag(&self) -> f32 {
        self.faintest_visible_mag
    }

    /// Set limiting visible star magnitude.
    pub const fn set_faintest_visible_mag(&mut self, mag: f32) {
        self.faintest_visible_mag = mag;
    }

    /// Bitmask of active render flags (serialized in `cel://` URLs as `rf`).
    #[must_use]
    pub const fn render_flags(&self) -> u64 {
        self.render_flags
    }

    /// Set render flags bitmask.
    pub const fn set_render_flags(&mut self, flags: u64) {
        self.render_flags = flags;
    }

    /// Advance simulation time (unless paused) and observer `Goto` journeys by `dt_real_secs`.
    pub fn tick(&mut self, dt_real_secs: f64) {
        if !dt_real_secs.is_finite() || dt_real_secs < 0.0 {
            return;
        }
        if !self.flags.paused {
            let dt_sim_days = (dt_real_secs * self.time_scale) / SECONDS_PER_DAY;
            self.tdb_jd += dt_sim_days;
        }
        self.observer.tick(dt_real_secs);
    }
}

#[cfg(test)]
mod tests {
    use alestia_astro::{DAYS_PER_YEAR, KM_PER_AU};

    use super::*;

    #[test]
    fn simulation_advances_100_years_and_supports_pause_reverse_and_light_time() {
        let mut sim = Simulation::new(J2000);
        // 100 Julian years in 1 real second via time scale
        let hundred_years_secs = 100.0 * DAYS_PER_YEAR * SECONDS_PER_DAY;
        sim.set_time_scale(hundred_years_secs);
        sim.tick(1.0);
        assert!((sim.time_jd() - (J2000 + 100.0 * DAYS_PER_YEAR)).abs() < 1e-6);

        // Pause freezes clock
        let frozen = sim.time_jd();
        sim.set_paused(true);
        sim.tick(10.0);
        assert!((sim.time_jd() - frozen).abs() < 1e-12);

        // Reverse time unwinds clock
        sim.set_paused(false);
        sim.reverse_time();
        sim.tick(1.0);
        assert!((sim.time_jd() - J2000).abs() < 1e-6);

        // Light-time delay at 1 AU (~499.005 seconds)
        sim.set_light_time_delay(true);
        let lt_s = Simulation::light_time_seconds(KM_PER_AU);
        assert!((lt_s - 499.004_784).abs() < 0.01);
        let eff_jd = sim.effective_target_time_jd(KM_PER_AU);
        // 1 f64 ULP at JD ~2.45e6 is ~4e-5 seconds, so 1e-3 s is tight.
        assert!(((sim.time_jd() - eff_jd) * SECONDS_PER_DAY - lt_s).abs() < 1e-3);
    }

    #[test]
    fn observer_goto_slerp_reaches_exact_arrival_pose() {
        let mut sim = Simulation::new(J2000);
        let target_pos = UniversalCoord::from_au(DVec3::new(1.0, 0.25, -0.5));
        let target_q = DQuat::from_rotation_y(1.25);

        sim.observer_mut().start_goto(target_pos, target_q, 2.0);
        assert!(sim.observer().is_traveling());

        // Midpoint is smoothly interpolated
        sim.tick(1.0);
        assert!(sim.observer().is_traveling());
        let mid_dist = sim.observer().position().distance_km(target_pos);
        assert!(mid_dist > 1.0e6);

        // Arrival snaps cleanly to exact destination pose
        sim.tick(1.0);
        assert!(!sim.observer().is_traveling());
        assert_eq!(sim.observer().position(), target_pos);
        assert!(sim.observer().orientation().dot(target_q).abs() > 1.0 - 1e-12);
    }
}
