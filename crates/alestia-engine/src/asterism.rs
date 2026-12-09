//! Constellation asterism stick-figure chains (`FR-020`).
//!
//! Matches Celestia's `Asterism` (`src/celengine/asterism.h`, `asterism.cpp`).

use alestia_math::Vec3;
use alestia_util::Color;

/// Ordered sequence of star positions forming one connected polyline of an [`Asterism`].
pub type AsterismChain = Vec<Vec3>;

/// Named constellation stick-figure consisting of one or more [`AsterismChain`] polylines.
#[derive(Clone, Debug, PartialEq)]
pub struct Asterism {
    name: String,
    chains: Vec<AsterismChain>,
    average_position: Vec3,
    active: bool,
    override_color: Option<Color>,
}

impl Asterism {
    /// Construct an [`Asterism`] and compute its normalized label anchor from the first chain.
    #[must_use]
    pub fn new(name: impl Into<String>, chains: Vec<AsterismChain>) -> Self {
        let sum = chains
            .first()
            .map_or(Vec3::ZERO, |first| first.iter().copied().sum::<Vec3>());
        let average_position = if sum.length_squared() > 0.0 {
            sum.normalize()
        } else {
            Vec3::ZERO
        };

        Self {
            name: name.into(),
            chains,
            average_position,
            active: true,
            override_color: None,
        }
    }

    /// Display name of the asterism.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Borrow all polyline chains.
    #[must_use]
    pub fn chains(&self) -> &[AsterismChain] {
        &self.chains
    }

    /// Normalized direction vector used for constellation label placement.
    #[must_use]
    pub const fn average_position(&self) -> Vec3 {
        self.average_position
    }

    /// Whether this asterism is currently visible.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Toggle visibility of this asterism.
    pub const fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Return the custom line color if overridden.
    #[must_use]
    pub const fn override_color(&self) -> Option<Color> {
        self.override_color
    }

    /// Set a custom rendering color for this asterism.
    pub const fn set_override_color(&mut self, color: Color) {
        self.override_color = Some(color);
    }

    /// Clear any custom rendering color override.
    pub const fn clear_override_color(&mut self) {
        self.override_color = None;
    }
}

/// Ordered collection of [`Asterism`] definitions.
pub type AsterismList = Vec<Asterism>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_normalized_average_position_and_color_override() {
        let mut ast = Asterism::new(
            "Orion",
            vec![vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 0.0)]],
        );
        assert_eq!(ast.name(), "Orion");
        assert_eq!(ast.chains().len(), 1);
        assert!((ast.average_position().length() - 1.0).abs() < 1e-6);
        assert!(ast.is_active());
        assert_eq!(ast.override_color(), None);

        let c = Color::from_rgb(0.2, 0.6, 1.0);
        ast.set_override_color(c);
        assert_eq!(ast.override_color(), Some(c));
        ast.clear_override_color();
        assert_eq!(ast.override_color(), None);
        ast.set_active(false);
        assert!(!ast.is_active());
    }
}
