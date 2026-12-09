//! Deep-sky objects (galaxies, globular clusters, open clusters, nebulae) (`FR-020`).
//!
//! Matches Celestia's `DeepSkyObject`, `Galaxy`, `Globular`, `OpenCluster`, `Nebula`,
//! and `DSODatabase` (`src/celengine/deepskyobj.h`, `dsodb.h`).

use std::collections::BTreeMap;

use alestia_astro::{LN_MAG, LY_PER_10PARSEC, abs_mag_to_irradiance, light_years_to_kilometers};
use alestia_math::{DVec3, Quat};

use crate::disposition::CatalogNumber;

/// Default sentinel absolute magnitude matching Celestia's `DSO_DEFAULT_ABS_MAGNITUDE`.
pub const DSO_DEFAULT_ABS_MAGNITUDE: f32 = -1000.0;

/// Broad deep-sky object category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DsoType {
    /// Spiral, elliptical, lenticular, or irregular galaxy (`Galaxy`).
    Galaxy,
    /// Globular star cluster (`Globular`).
    Globular,
    /// Open star cluster (`OpenCluster`).
    OpenCluster,
    /// Emission, reflection, dark, or planetary nebula (`Nebula`).
    Nebula,
}

impl DsoType {
    /// Parse a case-insensitive `.dsc` object type keyword.
    #[must_use]
    pub fn parse(keyword: &str) -> Option<Self> {
        match keyword.to_ascii_lowercase().as_str() {
            "galaxy" => Some(Self::Galaxy),
            "globular" => Some(Self::Globular),
            "opencluster" => Some(Self::OpenCluster),
            "nebula" => Some(Self::Nebula),
            _ => None,
        }
    }
}

/// Hubble morphological classification for galaxies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GalaxyType {
    /// Lenticular galaxy (`S0`).
    S0,
    /// Tightly wound spiral (`Sa`).
    Sa,
    /// Intermediate spiral (`Sb`).
    Sb,
    /// Loosely wound spiral (`Sc`).
    Sc,
    /// Tightly wound barred spiral (`SBa`).
    SBa,
    /// Intermediate barred spiral (`SBb`).
    SBb,
    /// Loosely wound barred spiral (`SBc`).
    SBc,
    /// Elliptical galaxy `E0`..`E7` (ellipticity index `0..=7`).
    Elliptical(u8),
    /// Irregular galaxy (`Irr`).
    Irr,
    /// Unrecognized or unspecified morphological type.
    #[default]
    Unknown,
}

impl GalaxyType {
    /// Parse a Hubble type string (e.g. `"Sb"`, `"SBc"`, `"E3"`, `"S0"`, `"Irr"`).
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "S0" => Self::S0,
            "Sa" => Self::Sa,
            "Sb" => Self::Sb,
            "Sc" => Self::Sc,
            "SBa" => Self::SBa,
            "SBb" => Self::SBb,
            "SBc" => Self::SBc,
            "Irr" => Self::Irr,
            "E0" => Self::Elliptical(0),
            "E1" => Self::Elliptical(1),
            "E2" => Self::Elliptical(2),
            "E3" => Self::Elliptical(3),
            "E4" => Self::Elliptical(4),
            "E5" => Self::Elliptical(5),
            "E6" => Self::Elliptical(6),
            "E7" => Self::Elliptical(7),
            _ => Self::Unknown,
        }
    }
}

/// Type-specific attributes for a [`DeepSkyObject`].
#[derive(Clone, Debug, PartialEq)]
pub enum DsoDetails {
    /// Galaxy morphological parameters.
    Galaxy {
        /// Hubble morphological type.
        galaxy_type: GalaxyType,
        /// Visual detail/brightness multiplier.
        detail: f32,
    },
    /// Globular cluster King-profile parameters.
    Globular {
        /// Core radius in arcminutes.
        core_radius: f32,
        /// King concentration parameter `c`.
        king_concentration: f32,
        /// Rendering detail scale.
        detail: f32,
    },
    /// Open cluster (no extra type-specific fields beyond base DSO).
    OpenCluster,
    /// Nebula with optional 3D mesh path.
    Nebula {
        /// Optional CMOD/3DS mesh path.
        mesh: Option<String>,
    },
}

/// A single Deep Sky Object in [`DsoDatabase`].
#[derive(Clone, Debug, PartialEq)]
pub struct DeepSkyObject {
    /// Assigned DSO catalog index.
    pub catalog_number: CatalogNumber,
    /// Ordered list of names/aliases (split on `:`).
    pub names: Vec<String>,
    /// Position in Celestia ecliptic light-years.
    pub position: DVec3,
    /// 3D orientation quaternion.
    pub orientation: Quat,
    /// Bounding radius in light-years.
    pub radius_ly: f32,
    /// Absolute visual magnitude (defaults to [`DSO_DEFAULT_ABS_MAGNITUDE`]).
    pub abs_mag: f32,
    /// Whether the DSO is rendered.
    pub visible: bool,
    /// Whether the DSO is pickable.
    pub clickable: bool,
    /// Optional `InfoURL`.
    pub info_url: Option<String>,
    /// Type-specific DSO details.
    pub details: DsoDetails,
}

impl DeepSkyObject {
    /// Return the [`DsoType`] of this object.
    #[must_use]
    pub const fn dso_type(&self) -> DsoType {
        match self.details {
            DsoDetails::Galaxy { .. } => DsoType::Galaxy,
            DsoDetails::Globular { .. } => DsoType::Globular,
            DsoDetails::OpenCluster => DsoType::OpenCluster,
            DsoDetails::Nebula { .. } => DsoType::Nebula,
        }
    }

    /// Primary display name of this DSO.
    #[must_use]
    pub fn primary_name(&self) -> &str {
        self.names.first().map_or("", String::as_str)
    }

    /// Natural log reference irradiance matching Celestia's `getLogReferenceIrradiance`.
    #[must_use]
    pub fn log_reference_irradiance(&self) -> f64 {
        -f64::from(self.abs_mag) / f64::from(LN_MAG)
    }

    /// Apparent irradiance at `distance_ly` light-years (clamped below at 10 pc).
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "matches Celestia DeepSkyObject::getApparentIrradiance f32 km cast"
    )]
    pub fn apparent_irradiance(&self, distance_ly: f64) -> f32 {
        let clamped_ly = distance_ly.max(LY_PER_10PARSEC);
        let distance_km = light_years_to_kilometers(clamped_ly) as f32;
        abs_mag_to_irradiance(self.abs_mag, distance_km)
    }
}

/// Collection of loaded Deep Sky Objects indexed by catalog number and case-insensitive name.
#[derive(Clone, Debug, Default)]
pub struct DsoDatabase {
    objects: Vec<DeepSkyObject>,
    name_index: BTreeMap<String, usize>,
    next_id: CatalogNumber,
}

impl DsoDatabase {
    /// Create an empty [`DsoDatabase`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            objects: Vec::new(),
            name_index: BTreeMap::new(),
            next_id: 0,
        }
    }

    /// Number of deep-sky objects stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Return `true` when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Append a [`DeepSkyObject`], assigning its [`CatalogNumber`] and indexing all aliases.
    pub fn insert(&mut self, mut dso: DeepSkyObject) -> CatalogNumber {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        dso.catalog_number = id;
        let idx = self.objects.len();
        for name in &dso.names {
            if !name.is_empty() {
                self.name_index.insert(name.to_lowercase(), idx);
            }
        }
        self.objects.push(dso);
        id
    }

    /// Look up a DSO by its assigned [`CatalogNumber`].
    #[must_use]
    pub fn get(&self, catalog_number: CatalogNumber) -> Option<&DeepSkyObject> {
        self.objects
            .iter()
            .find(|obj| obj.catalog_number == catalog_number)
    }

    /// Look up a DSO by any of its registered names (case-insensitive).
    #[must_use]
    pub fn find_by_name(&self, name: &str) -> Option<&DeepSkyObject> {
        let &idx = self.name_index.get(&name.to_lowercase())?;
        self.objects.get(idx)
    }

    /// Iterate over all loaded DSOs.
    pub fn iter(&self) -> impl Iterator<Item = &DeepSkyObject> {
        self.objects.iter()
    }

    /// Average absolute magnitude across all DSOs with realistic (`> -1000`) `AbsMag`.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "DSO catalog count fits accurately in f32 for average magnitude display"
    )]
    pub fn average_abs_mag(&self) -> f32 {
        let mut sum = 0.0_f32;
        let mut count = 0_usize;
        for dso in &self.objects {
            if dso.abs_mag > DSO_DEFAULT_ABS_MAGNITUDE {
                sum += dso.abs_mag;
                count += 1;
            }
        }
        if count == 0 { 0.0 } else { sum / count as f32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dso_and_galaxy_types() {
        assert_eq!(DsoType::parse("Galaxy"), Some(DsoType::Galaxy));
        assert_eq!(DsoType::parse("opencluster"), Some(DsoType::OpenCluster));
        assert_eq!(DsoType::parse("Unknown"), None);
        assert_eq!(GalaxyType::parse("SBb"), GalaxyType::SBb);
        assert_eq!(GalaxyType::parse("E4"), GalaxyType::Elliptical(4));
        assert_eq!(GalaxyType::parse("Irr"), GalaxyType::Irr);
    }

    #[test]
    fn dso_database_indexes_aliases_and_computes_average_mag() -> Result<(), String> {
        let mut db = DsoDatabase::new();
        let id = db.insert(DeepSkyObject {
            catalog_number: 0,
            names: vec![String::from("M 31"), String::from("NGC 224")],
            position: DVec3::new(1000.0, 2000.0, 3000.0),
            orientation: Quat::IDENTITY,
            radius_ly: 110_000.0,
            abs_mag: -21.5,
            visible: true,
            clickable: true,
            info_url: None,
            details: DsoDetails::Galaxy {
                galaxy_type: GalaxyType::Sb,
                detail: 1.0,
            },
        });
        assert_eq!(id, 0);
        let found = db.find_by_name("ngc 224").ok_or("missing NGC 224")?;
        assert_eq!(found.primary_name(), "M 31");
        assert_eq!(found.dso_type(), DsoType::Galaxy);
        assert!((db.average_abs_mag() - (-21.5)).abs() < 1e-5);
        assert!(found.apparent_irradiance(2.5e6) > 0.0);
        Ok(())
    }
}
