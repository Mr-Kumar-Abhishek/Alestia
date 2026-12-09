//! Multi-phase [`Timeline`] and reference frame specifications for solar-system bodies (`FR-019`).
//!
//! Matches Celestia's `Timeline`, `TimelinePhase`, and `.ssc` `OrbitFrame`/`BodyFrame` blocks.

use std::fmt;
use std::sync::Arc;

use alestia_ephem::{Orbit, RotationModel};

/// Maximum permitted nesting depth for reference frames (matching Celestia's `MaxFrameDepth`).
pub const MAX_FRAME_DEPTH: usize = 50;

/// Reference frame specification parsed from an `.ssc` `OrbitFrame` or `BodyFrame` block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceFrameSpec {
    /// Default J2000 ecliptic frame centered on the parent body/star.
    EclipticJ2000 {
        /// Optional explicit center object path (e.g. `"Sol/Earth"`).
        center: Option<String>,
    },
    /// J2000 equatorial frame centered on an object.
    EquatorJ2000 {
        /// Optional explicit center object path.
        center: Option<String>,
    },
    /// Mean equator of date frame centered on a body.
    MeanEquator {
        /// Center object path.
        center: Option<String>,
        /// Target body whose equator defines the frame.
        object: Option<String>,
    },
    /// Body-fixed rotating reference frame.
    BodyFixed {
        /// Center body path.
        center: Option<String>,
    },
    /// Two-vector dynamically defined frame (`Primary` + `Secondary` axes).
    TwoVector {
        /// Center object path.
        center: Option<String>,
        /// Primary axis label (`"x"`, `"-x"`, `"y"`, `"-y"`, `"z"`, `"-z"`).
        primary_axis: Option<String>,
        /// Secondary axis label.
        secondary_axis: Option<String>,
    },
    /// Universal J2000 ecliptic frame anchored at the solar system barycenter.
    Universal,
}

impl Default for ReferenceFrameSpec {
    fn default() -> Self {
        Self::EclipticJ2000 { center: None }
    }
}

/// A single contiguous time interval in a body's [`Timeline`].
#[derive(Clone)]
pub struct TimelinePhase {
    /// Start epoch (Julian Date TDB); `f64::NEG_INFINITY` means unbounded past.
    pub beginning: f64,
    /// End epoch (Julian Date TDB); `f64::INFINITY` means unbounded future.
    pub ending: f64,
    /// Reference frame for the orbit during this phase.
    pub orbit_frame: ReferenceFrameSpec,
    /// Reference frame for body orientation during this phase.
    pub body_frame: ReferenceFrameSpec,
    /// Orbital trajectory active during this phase.
    pub orbit: Option<Arc<dyn Orbit>>,
    /// Rotational model active during this phase.
    pub rotation: Option<Arc<dyn RotationModel>>,
    /// Optional custom/named orbit identifier (e.g. `"vsop87-earth"`).
    pub custom_orbit: Option<String>,
    /// Optional sampled trajectory file reference (`.xyz`/`.xyzv`/`.xyzvbin`).
    pub sampled_trajectory: Option<String>,
}

impl fmt::Debug for TimelinePhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimelinePhase")
            .field("beginning", &self.beginning)
            .field("ending", &self.ending)
            .field("orbit_frame", &self.orbit_frame)
            .field("body_frame", &self.body_frame)
            .field("has_orbit", &self.orbit.is_some())
            .field("has_rotation", &self.rotation.is_some())
            .field("custom_orbit", &self.custom_orbit)
            .field("sampled_trajectory", &self.sampled_trajectory)
            .finish()
    }
}

impl Default for TimelinePhase {
    fn default() -> Self {
        Self {
            beginning: f64::NEG_INFINITY,
            ending: f64::INFINITY,
            orbit_frame: ReferenceFrameSpec::default(),
            body_frame: ReferenceFrameSpec::default(),
            orbit: None,
            rotation: None,
            custom_orbit: None,
            sampled_trajectory: None,
        }
    }
}

impl TimelinePhase {
    /// Return `true` if `tdb` falls within `[beginning, ending)`.
    #[must_use]
    pub fn includes(&self, tdb: f64) -> bool {
        tdb >= self.beginning && tdb < self.ending
    }
}

/// Ordered sequence of contiguous [`TimelinePhase`] intervals governing a body's motion.
#[derive(Clone, Debug, Default)]
pub struct Timeline {
    phases: Vec<TimelinePhase>,
}

impl Timeline {
    /// Create an empty [`Timeline`].
    #[must_use]
    pub const fn new() -> Self {
        Self { phases: Vec::new() }
    }

    /// Construct a [`Timeline`] containing a single phase.
    #[must_use]
    pub fn single(phase: TimelinePhase) -> Self {
        Self {
            phases: vec![phase],
        }
    }

    /// Append a phase to the timeline.
    ///
    /// Returns `false` if the phase has `beginning >= ending` (or non-finite invalid ordering)
    /// or starts before the previous phase ends.
    pub fn append_phase(&mut self, phase: TimelinePhase) -> bool {
        if phase.beginning.is_nan() || phase.ending.is_nan() || phase.beginning >= phase.ending {
            return false;
        }
        if let Some(prev) = self.phases.last()
            && phase.beginning < prev.ending
        {
            return false;
        }
        self.phases.push(phase);
        true
    }

    /// Number of phases in the timeline.
    #[must_use]
    pub fn phase_count(&self) -> usize {
        self.phases.len()
    }

    /// Borrow all timeline phases in chronological order.
    #[must_use]
    pub fn phases(&self) -> &[TimelinePhase] {
        &self.phases
    }

    /// Mutably borrow the first phase if present.
    pub fn first_phase_mut(&mut self) -> Option<&mut TimelinePhase> {
        self.phases.first_mut()
    }

    /// Start time of the first phase, or `f64::INFINITY` if empty.
    #[must_use]
    pub fn start_time(&self) -> f64 {
        self.phases
            .first()
            .map_or(f64::INFINITY, |phase| phase.beginning)
    }

    /// End time of the last phase, or `f64::NEG_INFINITY` if empty.
    #[must_use]
    pub fn end_time(&self) -> f64 {
        self.phases
            .last()
            .map_or(f64::NEG_INFINITY, |phase| phase.ending)
    }

    /// Return `true` if `tdb` lies within the timeline's active span.
    #[must_use]
    pub fn includes(&self, tdb: f64) -> bool {
        !self.phases.is_empty() && tdb >= self.start_time() && tdb <= self.end_time()
    }

    /// Find the active [`TimelinePhase`] for epoch `tdb`.
    #[must_use]
    pub fn find_phase(&self, tdb: f64) -> Option<&TimelinePhase> {
        self.phases
            .iter()
            .find(|phase| phase.includes(tdb))
            .or_else(|| {
                self.phases
                    .last()
                    .filter(|last| tdb >= last.beginning && tdb <= last.ending)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_validates_ordering_and_finds_phases() {
        let mut timeline = Timeline::new();
        assert!(timeline.append_phase(TimelinePhase {
            beginning: 2_450_000.0,
            ending: 2_451_545.0,
            ..TimelinePhase::default()
        }));
        // Overlapping phase rejected
        assert!(!timeline.append_phase(TimelinePhase {
            beginning: 2_451_000.0,
            ending: 2_452_000.0,
            ..TimelinePhase::default()
        }));
        // Contiguous next phase accepted
        assert!(timeline.append_phase(TimelinePhase {
            beginning: 2_451_545.0,
            ending: 2_455_000.0,
            ..TimelinePhase::default()
        }));

        assert_eq!(timeline.phase_count(), 2);
        assert!(timeline.includes(2_451_545.0));
        assert!(!timeline.includes(2_449_000.0));
        assert_eq!(
            timeline.find_phase(2_451_000.0).map(|p| p.beginning),
            Some(2_450_000.0)
        );
        assert_eq!(
            timeline.find_phase(2_452_000.0).map(|p| p.beginning),
            Some(2_451_545.0)
        );
    }
}
