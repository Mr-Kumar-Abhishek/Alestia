//! Observer reference frames (all 6 Celestia modes) and `TwoVector` frames (`FR-026`).
//!
//! Supports `Universal`, `Ecliptic`, `Equatorial`, `BodyFixed`, `PhaseLock`, and `Chase`
//! observer coordinate systems, plus orthonormal `TwoVector` frame construction.

use alestia_math::{DMat3, DQuat, DVec3};

use crate::universal_coord::UniversalCoord;

/// The 6 standard Celestia observer coordinate systems (`FR-026`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CoordinateSystem {
    /// Inertial J2000 universal ecliptic frame (free flight).
    #[default]
    Universal,
    /// Ecliptic frame centered on the target object (`Follow`).
    Ecliptic,
    /// Mean equatorial frame of the target object (`Equatorial`).
    Equatorial,
    /// Co-rotating body-fixed frame (`SyncOrbit`).
    BodyFixed,
    /// Two-vector frame locking the target-to-reference vector (`PhaseLock`).
    PhaseLock,
    /// Two-vector frame aligned with the target's velocity vector (`Chase`).
    Chase,
}

impl CoordinateSystem {
    /// Short Celestia `cel://` mode name for this coordinate system.
    #[must_use]
    pub const fn cel_mode_name(self) -> &'static str {
        match self {
            Self::Universal => "Freeflight",
            Self::Ecliptic => "Follow",
            Self::Equatorial => "Equatorial",
            Self::BodyFixed => "SyncOrbit",
            Self::PhaseLock => "PhaseLock",
            Self::Chase => "Chase",
        }
    }

    /// Parse a Celestia `cel://` mode name (case-insensitive).
    #[must_use]
    pub fn parse_cel_mode(mode: &str) -> Option<Self> {
        if mode.eq_ignore_ascii_case("Freeflight") || mode.eq_ignore_ascii_case("Universal") {
            Some(Self::Universal)
        } else if mode.eq_ignore_ascii_case("Follow") || mode.eq_ignore_ascii_case("Ecliptic") {
            Some(Self::Ecliptic)
        } else if mode.eq_ignore_ascii_case("Equatorial") {
            Some(Self::Equatorial)
        } else if mode.eq_ignore_ascii_case("SyncOrbit") || mode.eq_ignore_ascii_case("BodyFixed") {
            Some(Self::BodyFixed)
        } else if mode.eq_ignore_ascii_case("PhaseLock") || mode.eq_ignore_ascii_case("Lock") {
            Some(Self::PhaseLock)
        } else if mode.eq_ignore_ascii_case("Chase") {
            Some(Self::Chase)
        } else {
            None
        }
    }
}

/// Signed cardinal axis index used by [`two_vector_orientation`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameAxis {
    /// `+X` axis.
    PosX,
    /// `-X` axis.
    NegX,
    /// `+Y` axis.
    PosY,
    /// `-Y` axis.
    NegY,
    /// `+Z` axis.
    PosZ,
    /// `-Z` axis.
    NegZ,
}

impl FrameAxis {
    /// Parse a Celestia axis string (`"x"`, `"-x"`, `"y"`, `"-y"`, `"z"`, `"-z"`).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "x" | "+x" => Some(Self::PosX),
            "-x" => Some(Self::NegX),
            "y" | "+y" => Some(Self::PosY),
            "-y" => Some(Self::NegY),
            "z" | "+z" => Some(Self::PosZ),
            "-z" => Some(Self::NegZ),
            _ => None,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::PosX | Self::NegX => 0,
            Self::PosY | Self::NegY => 1,
            Self::PosZ | Self::NegZ => 2,
        }
    }

    const fn sign(self) -> f64 {
        match self {
            Self::PosX | Self::PosY | Self::PosZ => 1.0,
            Self::NegX | Self::NegY | Self::NegZ => -1.0,
        }
    }
}

/// Build an orthonormal rotation quaternion from a primary and secondary axis pair (`TwoVector`).
///
/// Matches Celestia's `TwoVectorFrame::getOrientation` right-handed Gram–Schmidt construction.
/// Returns `None` if both axes share the same coordinate index or either vector is degenerate/parallel.
#[must_use]
pub fn two_vector_orientation(
    primary_axis: FrameAxis,
    primary_vec: DVec3,
    secondary_axis: FrameAxis,
    secondary_vec: DVec3,
) -> Option<DQuat> {
    let p_idx = primary_axis.index();
    let s_idx = secondary_axis.index();
    if p_idx == s_idx {
        return None;
    }

    let p_len = primary_vec.length();
    if !p_len.is_finite() || p_len <= 1e-15 {
        return None;
    }
    let e_primary = (primary_vec / p_len) * primary_axis.sign();

    // Orthogonalize secondary against primary
    let proj = secondary_vec - e_primary * secondary_vec.dot(e_primary);
    let s_len = proj.length();
    if !s_len.is_finite() || s_len <= 1e-15 {
        return None;
    }
    let e_secondary = (proj / s_len) * secondary_axis.sign();

    let mut cols = [DVec3::ZERO; 3];
    cols[p_idx] = e_primary;
    cols[s_idx] = e_secondary;

    // Determine remaining third axis index via right-handed cross product
    let t_idx = 3 - p_idx - s_idx;
    cols[t_idx] = match t_idx {
        0 => cols[1].cross(cols[2]),
        1 => cols[2].cross(cols[0]),
        _ => cols[0].cross(cols[1]),
    };

    // Ensure right-handedness (det = +1)
    let mat = DMat3::from_cols(cols[0], cols[1], cols[2]);
    if mat.determinant() < 0.0 {
        return None;
    }
    Some(DQuat::from_mat3(&mat).normalize())
}

/// Resolved observer reference frame at a specific simulation epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct ObserverFrame {
    /// Active coordinate system mode.
    pub coord_sys: CoordinateSystem,
    /// Name/path of the primary target object (empty for [`CoordinateSystem::Universal`]).
    pub target_name: String,
    /// Name/path of the secondary reference object (used for [`CoordinateSystem::PhaseLock`]).
    pub reference_name: String,
    /// Resolved frame origin in universal coordinates.
    pub origin: UniversalCoord,
    /// Resolved frame orientation rotating frame-local vectors into universal J2000 space.
    pub orientation: DQuat,
}

impl Default for ObserverFrame {
    fn default() -> Self {
        Self::universal()
    }
}

impl ObserverFrame {
    /// Construct the default inertial [`CoordinateSystem::Universal`] frame.
    #[must_use]
    pub fn universal() -> Self {
        Self {
            coord_sys: CoordinateSystem::Universal,
            target_name: String::new(),
            reference_name: String::new(),
            origin: UniversalCoord::ZERO,
            orientation: DQuat::IDENTITY,
        }
    }

    /// Construct a `Follow` (ecliptic) frame anchored at `target_pos`.
    #[must_use]
    pub fn ecliptic(target_name: impl Into<String>, target_pos: UniversalCoord) -> Self {
        Self {
            coord_sys: CoordinateSystem::Ecliptic,
            target_name: target_name.into(),
            reference_name: String::new(),
            origin: target_pos,
            orientation: DQuat::IDENTITY,
        }
    }

    /// Construct an `Equatorial` frame aligned with a body's equatorial plane (`equator_orientation`).
    #[must_use]
    pub fn equatorial(
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        equator_orientation: DQuat,
    ) -> Self {
        Self {
            coord_sys: CoordinateSystem::Equatorial,
            target_name: target_name.into(),
            reference_name: String::new(),
            origin: target_pos,
            orientation: equator_orientation.normalize(),
        }
    }

    /// Construct a `SyncOrbit` (`BodyFixed`) frame co-rotating with the target body.
    #[must_use]
    pub fn body_fixed(
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        body_orientation: DQuat,
    ) -> Self {
        Self {
            coord_sys: CoordinateSystem::BodyFixed,
            target_name: target_name.into(),
            reference_name: String::new(),
            origin: target_pos,
            orientation: body_orientation.normalize(),
        }
    }

    /// Construct a `PhaseLock` two-vector frame pointing `-Z` toward `ref_pos` and `+Y` toward `up_hint`.
    #[must_use]
    pub fn phase_lock(
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        reference_name: impl Into<String>,
        ref_pos: UniversalCoord,
        up_hint: DVec3,
    ) -> Self {
        let to_ref = ref_pos.offset_from_km(target_pos);
        let orientation = two_vector_orientation(FrameAxis::NegZ, to_ref, FrameAxis::PosY, up_hint)
            .or_else(|| two_vector_orientation(FrameAxis::NegZ, to_ref, FrameAxis::PosY, DVec3::X))
            .unwrap_or(DQuat::IDENTITY);
        Self {
            coord_sys: CoordinateSystem::PhaseLock,
            target_name: target_name.into(),
            reference_name: reference_name.into(),
            origin: target_pos,
            orientation,
        }
    }

    /// Construct a `Chase` two-vector frame aligned with `velocity_km_s`.
    #[must_use]
    pub fn chase(
        target_name: impl Into<String>,
        target_pos: UniversalCoord,
        velocity_km_s: DVec3,
        up_hint: DVec3,
    ) -> Self {
        let orientation =
            two_vector_orientation(FrameAxis::NegZ, velocity_km_s, FrameAxis::PosY, up_hint)
                .or_else(|| {
                    two_vector_orientation(
                        FrameAxis::NegZ,
                        velocity_km_s,
                        FrameAxis::PosY,
                        DVec3::X,
                    )
                })
                .unwrap_or(DQuat::IDENTITY);
        Self {
            coord_sys: CoordinateSystem::Chase,
            target_name: target_name.into(),
            reference_name: String::new(),
            origin: target_pos,
            orientation,
        }
    }

    /// Convert a frame-local position offset (km) into [`UniversalCoord`].
    #[must_use]
    pub fn local_km_to_universal(&self, local_km: DVec3) -> UniversalCoord {
        let rotated = self.orientation * local_km;
        self.origin.offset_km(rotated)
    }

    /// Convert a [`UniversalCoord`] into a frame-local position offset (km).
    #[must_use]
    pub fn universal_to_local_km(&self, universal: UniversalCoord) -> DVec3 {
        let delta = universal.offset_from_km(self.origin);
        self.orientation.conjugate() * delta
    }

    /// Convert a frame-local orientation quaternion into universal J2000 space.
    #[must_use]
    pub fn local_orientation_to_universal(&self, local_q: DQuat) -> DQuat {
        (self.orientation * local_q).normalize()
    }

    /// Convert a universal orientation quaternion into this frame's local orientation.
    #[must_use]
    pub fn universal_to_local_orientation(&self, univ_q: DQuat) -> DQuat {
        (self.orientation.conjugate() * univ_q).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_observer_frames_and_two_vector_roundtrip() -> Result<(), String> {
        let sun = UniversalCoord::ZERO;
        let earth = UniversalCoord::from_au(DVec3::new(1.0, 0.0, 0.0));
        let local_iss = DVec3::new(6778.0, 120.0, -45.0);
        let local_q = DQuat::from_rotation_y(0.7);

        let frames = [
            ObserverFrame::universal(),
            ObserverFrame::ecliptic("Sol/Earth", earth),
            ObserverFrame::equatorial("Sol/Earth", earth, DQuat::from_rotation_x(0.409)),
            ObserverFrame::body_fixed("Sol/Earth", earth, DQuat::from_rotation_y(1.23)),
            ObserverFrame::phase_lock("Sol/Earth", earth, "Sol", sun, DVec3::Y),
            ObserverFrame::chase("Sol/Earth", earth, DVec3::new(0.0, 0.0, -29.78), DVec3::Y),
        ];

        for frame in &frames {
            let univ = frame.local_km_to_universal(local_iss);
            let back = frame.universal_to_local_km(univ);
            assert!(
                (back - local_iss).length() < 1e-6,
                "frame {:?} drift: {}",
                frame.coord_sys,
                (back - local_iss).length()
            );

            let univ_q = frame.local_orientation_to_universal(local_q);
            let back_q = frame.universal_to_local_orientation(univ_q);
            assert!(back_q.dot(local_q).abs() > 1.0 - 1e-12);
        }

        // TwoVector rejects parallel or same-axis specs
        assert!(
            two_vector_orientation(FrameAxis::PosX, DVec3::X, FrameAxis::NegX, DVec3::Y).is_none()
        );
        assert!(
            two_vector_orientation(FrameAxis::PosX, DVec3::X, FrameAxis::PosY, DVec3::X).is_none()
        );
        let tv = two_vector_orientation(FrameAxis::PosX, DVec3::Y, FrameAxis::PosY, DVec3::Z)
            .ok_or("valid two_vector")?;
        assert!(((tv * DVec3::X) - DVec3::Y).length() < 1e-12);
        assert!(((tv * DVec3::Y) - DVec3::Z).length() < 1e-12);

        for mode in [
            CoordinateSystem::Universal,
            CoordinateSystem::Ecliptic,
            CoordinateSystem::Equatorial,
            CoordinateSystem::BodyFixed,
            CoordinateSystem::PhaseLock,
            CoordinateSystem::Chase,
        ] {
            assert_eq!(
                CoordinateSystem::parse_cel_mode(mode.cel_mode_name()),
                Some(mode)
            );
        }
        Ok(())
    }
}
