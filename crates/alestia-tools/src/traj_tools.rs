//! Trajectory compilers and converters (`xyzv2bin`, `bin2xyzv`, `spice2xyzv`) (`FR-046`, `US-S12-02`).

use std::fmt::Write as _;

use alestia_astro::SECONDS_PER_DAY;
use alestia_ephem::Orbit;
use alestia_ephem::sampled::{SampledOrbitXyzv, TrajectoryInterpolation};
use alestia_math::DVec3;

use crate::error::ToolError;

/// Maximum number of samples emitted by a single [`sample_orbit_to_xyzv`] invocation (OOM guard).
pub const MAX_TRAJECTORY_SAMPLES: usize = 10_000_000;

/// Byte order used when encoding binary `CELXYZV\0` (`.xyzvbin`) trajectories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Endianness {
    /// Little-endian IEEE-754 payload (`1234` marker).
    #[default]
    Little,
    /// Big-endian IEEE-754 payload (`4321` marker).
    Big,
}

/// Convert an ASCII `.xyzv` trajectory into a binary `CELXYZV\0` (`.xyzvbin`) buffer (`xyzv2bin`).
///
/// # Errors
/// Returns [`ToolError::Sample`] when the ASCII trajectory contains malformed tokens or zero valid samples.
pub fn xyzv_to_bin(ascii: &str, endianness: Endianness) -> Result<Vec<u8>, ToolError> {
    let orbit = SampledOrbitXyzv::from_xyzv_str(ascii, TrajectoryInterpolation::Cubic)?;
    Ok(orbit.to_xyzvbin(endianness == Endianness::Little))
}

/// Decode a binary `CELXYZV\0` (`.xyzvbin`) buffer back into an ASCII `.xyzv` trajectory (`bin2xyzv`).
///
/// Coordinates are converted back from Celestia's internal ecliptic frame `(x, z, -y)` to
/// standard `(x, y, z)` (`km`) and velocities from `km/day` to `km/s` for round-trip parity.
///
/// # Errors
/// Returns [`ToolError::Sample`] if the binary header or payload is invalid.
pub fn bin_to_xyzv(bytes: &[u8]) -> Result<String, ToolError> {
    let orbit = SampledOrbitXyzv::from_xyzvbin(bytes, TrajectoryInterpolation::Cubic)?;
    let (start, end) = orbit.valid_range();
    let samples = orbit.sample(start, end);
    let mut out = String::with_capacity(samples.len() * 96);
    for s in samples {
        let pos = from_celestia_coords(s.position);
        let vel = from_celestia_coords(s.velocity) / SECONDS_PER_DAY;
        let _ = writeln!(
            out,
            "{:.12} {:.12} {:.12} {:.12} {:.12} {:.12} {:.12}",
            s.time, pos.x, pos.y, pos.z, vel.x, vel.y, vel.z
        );
    }
    Ok(out)
}

/// Sample any [`Orbit`] over `[start_tdb, end_tdb]` at `step_days` into ASCII `.xyzv` text.
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] when time bounds or step size are non-finite,
/// non-positive, or exceed [`MAX_TRAJECTORY_SAMPLES`].
pub fn sample_orbit_to_xyzv(
    orbit: &dyn Orbit,
    start_tdb: f64,
    end_tdb: f64,
    step_days: f64,
) -> Result<String, ToolError> {
    if !start_tdb.is_finite() || !end_tdb.is_finite() || end_tdb < start_tdb {
        return Err(ToolError::InvalidArgument(String::from(
            "start_tdb and end_tdb must be finite with start_tdb <= end_tdb",
        )));
    }
    if !step_days.is_finite() || step_days <= 0.0 {
        return Err(ToolError::InvalidArgument(String::from(
            "step_days must be finite and strictly positive",
        )));
    }

    let span = end_tdb - start_tdb;
    let steps_f64 = (span / step_days).floor();
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "MAX_TRAJECTORY_SAMPLES (10_000_000) fits exactly in f64 and steps_f64 is bounded"
    )]
    let steps = if steps_f64 > MAX_TRAJECTORY_SAMPLES as f64 {
        return Err(ToolError::InvalidArgument(format!(
            "requested sample count exceeds safety cap ({MAX_TRAJECTORY_SAMPLES})"
        )));
    } else {
        steps_f64 as usize
    };

    let mut out = String::with_capacity((steps + 2) * 96);
    for i in 0..=steps {
        #[expect(
            clippy::cast_precision_loss,
            reason = "sample index is capped at 10_000_000 which fits exactly in f64"
        )]
        let t = (start_tdb + (i as f64) * step_days).min(end_tdb);
        write_orbit_xyzv_line(&mut out, orbit, t);
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "steps is capped at 10_000_000 which fits exactly in f64"
    )]
    let last_t = start_tdb + (steps as f64) * step_days;
    if end_tdb - last_t > 1e-12 {
        write_orbit_xyzv_line(&mut out, orbit, end_tdb);
    }

    Ok(out)
}

fn write_orbit_xyzv_line(out: &mut String, orbit: &dyn Orbit, tdb: f64) {
    let pos = from_celestia_coords(orbit.position_at_time(tdb));
    let vel = from_celestia_coords(orbit.velocity_at_time(tdb)) / SECONDS_PER_DAY;
    let _ = writeln!(
        out,
        "{tdb:.12} {:.12} {:.12} {:.12} {:.12} {:.12} {:.12}",
        pos.x, pos.y, pos.z, vel.x, vel.y, vel.z
    );
}

const fn from_celestia_coords(cel: DVec3) -> DVec3 {
    DVec3::new(cel.x, -cel.z, cel.y)
}

/// Sample a `SPICE`-backed [`alestia_ephem::spice::SpiceOrbit`] into ASCII `.xyzv` text
/// (`spice2xyzv`, requires `--features spice`).
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] if time bounds or step size are invalid.
#[cfg(feature = "spice")]
pub fn spice_orbit_to_xyzv(
    orbit: &alestia_ephem::spice::SpiceOrbit,
    start_tdb: f64,
    end_tdb: f64,
    step_days: f64,
) -> Result<String, ToolError> {
    sample_orbit_to_xyzv(orbit, start_tdb, end_tdb, step_days)
}

/// Validate a list of SPICE kernel filenames into a [`alestia_ephem::spice::SpiceKernelManifest`].
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] if any kernel extension is unsupported or the list is empty.
#[cfg(feature = "spice")]
pub fn build_spice_manifest(
    kernels: &[&str],
) -> Result<alestia_ephem::spice::SpiceKernelManifest, ToolError> {
    if kernels.is_empty() {
        return Err(ToolError::InvalidArgument(String::from(
            "spice2xyzv requires at least one SPICE kernel path",
        )));
    }
    let mut manifest = alestia_ephem::spice::SpiceKernelManifest::new();
    for path in kernels {
        manifest
            .push_named(*path)
            .map_err(|err| ToolError::InvalidArgument(format!("SPICE kernel error: {err}")))?;
    }
    Ok(manifest)
}
