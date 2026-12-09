//! Object [`Selection`], ray-pick intersection, and natural-sorted autocomplete (`FR-031`).

use std::cmp::Ordering;

use alestia_math::{DVec3, Ray3, Sphere, ray_sphere_intersection};
use alestia_util::strnatcasecmp;

use crate::disposition::CatalogNumber;

/// Currently selected astronomical object in a simulation or view.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Selection {
    /// No object selected.
    #[default]
    Empty,
    /// Selected star or stellar barycenter.
    Star {
        /// Star catalog number.
        catalog_number: CatalogNumber,
        /// Primary display name.
        name: String,
    },
    /// Selected solar-system body identified by canonical path (e.g. `"Sol/Earth"`).
    Body(String),
    /// Selected deep-sky object.
    Dso {
        /// DSO catalog number.
        catalog_number: CatalogNumber,
        /// Primary display name.
        name: String,
    },
    /// Selected surface location on a body.
    Location {
        /// Parent body path.
        parent_body: String,
        /// Location name.
        name: String,
    },
}

impl Selection {
    /// Return `true` when nothing is selected.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// Return the canonical display or path string for this selection (empty when [`Self::Empty`]).
    #[must_use]
    pub fn display_name(&self) -> &str {
        match self {
            Self::Empty => "",
            Self::Star { name, .. } | Self::Dso { name, .. } | Self::Location { name, .. } => name,
            Self::Body(path) => path,
        }
    }
}

/// Candidate sphere tested by [`ray_pick_nearest`].
#[derive(Clone, Debug, PartialEq)]
pub struct PickCandidate {
    /// Selection handle returned if this candidate wins.
    pub selection: Selection,
    /// Bounding sphere center in the ray's coordinate frame.
    pub center: DVec3,
    /// Bounding sphere radius in the ray's coordinate units.
    pub radius: f64,
}

/// Result of a successful [`ray_pick_nearest`] query.
#[derive(Clone, Debug, PartialEq)]
pub struct PickResult {
    /// Winning object [`Selection`].
    pub selection: Selection,
    /// Distance along the pick ray to the nearest hit point.
    pub distance: f64,
}

/// Cast `ray` against `candidates` and return the closest intersected [`Selection`].
#[must_use]
pub fn ray_pick_nearest(ray: &Ray3, candidates: &[PickCandidate]) -> Option<PickResult> {
    let mut best: Option<PickResult> = None;
    for cand in candidates {
        if cand.radius <= 0.0 || !cand.radius.is_finite() {
            continue;
        }
        let sphere = Sphere::new(cand.center, cand.radius);
        if let Some(dist) = ray_sphere_intersection(ray, &sphere)
            && best.as_ref().is_none_or(|b| dist < b.distance)
        {
            best = Some(PickResult {
                selection: cand.selection.clone(),
                distance: dist,
            });
        }
    }
    best
}

/// Filter and naturally sort object names matching `prefix` (case-insensitive) (`FR-031`).
///
/// Uses Celestia's natural numeric ordering (`strnatcasecmp`), so `"HIP 2"` precedes `"HIP 10"`.
#[must_use]
pub fn complete_names<'a>(
    candidates: impl IntoIterator<Item = &'a str>,
    prefix: &str,
    limit: usize,
) -> Vec<String> {
    let prefix_lower = prefix.to_lowercase();
    let mut matches: Vec<String> = candidates
        .into_iter()
        .filter(|name| {
            prefix_lower.is_empty() || name.to_lowercase().starts_with(&prefix_lower)
        })
        .map(str::to_owned)
        .collect();

    matches.sort_by(|a, b| match strnatcasecmp(a, b) {
        Ordering::Equal => a.cmp(b),
        other => other,
    });
    matches.dedup();
    if matches.len() > limit {
        matches.truncate(limit);
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_pick_selects_nearest_intersected_object() -> Result<(), String> {
        let ray = Ray3::new(DVec3::ZERO, DVec3::X);
        let candidates = [
            PickCandidate {
                selection: Selection::Body(String::from("Sol/Mars")),
                center: DVec3::new(100.0, 0.0, 0.0),
                radius: 5.0,
            },
            PickCandidate {
                selection: Selection::Body(String::from("Sol/Earth")),
                center: DVec3::new(20.0, 0.0, 0.0),
                radius: 2.0,
            },
            PickCandidate {
                selection: Selection::Body(String::from("Sol/Venus")),
                center: DVec3::new(10.0, 50.0, 0.0),
                radius: 2.0,
            },
        ];

        let hit = ray_pick_nearest(&ray, &candidates).ok_or("expected pick hit")?;
        assert_eq!(hit.selection, Selection::Body(String::from("Sol/Earth")));
        assert!((hit.distance - 18.0).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn completion_filters_case_insensitively_with_natural_numeric_sort() {
        let names = ["HIP 100", "HIP 2", "HIP 10", "Sirius", "hip 20", "HIP 2"];
        let results = complete_names(names, "hip ", 10);
        assert_eq!(results, vec!["HIP 2", "HIP 10", "hip 20", "HIP 100"]);
    }
}
