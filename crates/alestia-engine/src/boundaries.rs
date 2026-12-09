//! IAU constellation boundary polylines (`FR-020`).
//!
//! Matches Celestia's `ConstellationBoundaries` (`src/celengine/boundaries.h`, `boundaries.cpp`).

use alestia_math::Vec3;

/// Celestial sphere radius (in light-years) at which constellation boundary vertices are placed.
pub const BOUNDARIES_DRAW_DISTANCE: f32 = 10_000.0;

/// Single connected polyline of constellation boundary vertices in celestial Cartesian space.
pub type BoundaryChain = Vec<Vec3>;

/// Collection of IAU constellation boundary polylines loaded from `boundaries.dat`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConstellationBoundaries {
    chains: Vec<BoundaryChain>,
}

impl ConstellationBoundaries {
    /// Construct [`ConstellationBoundaries`] from pre-built polyline chains.
    #[must_use]
    pub const fn new(chains: Vec<BoundaryChain>) -> Self {
        Self { chains }
    }

    /// Borrow all boundary polyline chains.
    #[must_use]
    pub fn chains(&self) -> &[BoundaryChain] {
        &self.chains
    }

    /// Total number of boundary chains.
    #[must_use]
    pub fn len(&self) -> usize {
        self.chains.len()
    }

    /// Return `true` if no boundary chains are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }
}
