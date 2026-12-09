//! Star domain model, name resolution, cross-indices, and star database (`FR-017`, `FR-018`).
//!
//! Matches Celestia's `Star`, `StarDetails`, `StarNameDatabase`, and `StarDatabase`
//! (`src/celengine/star.h`, `starname.cpp`, `stardb.cpp`).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use alestia_astro::{
    abs_mag_to_irradiance, abs_to_app_mag, light_years_to_kilometers_f32, mag_to_irradiance,
};
use alestia_ephem::{Orbit, RotationModel};
use alestia_math::Vec3;
use alestia_util::canonical_greek_abbreviation;

use crate::constellation::parse_constellation;
use crate::disposition::{CatalogNumber, INVALID_INDEX};
use crate::stellar_class::StellarClass;

/// Cross-index catalog identifiers supported by [`StarNameDatabase`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StarCatalog {
    /// Henry Draper (`HD`) catalog cross-index (`starxindex-hd.dat`).
    HenryDraper = 0,
    /// Smithsonian Astrophysical Observatory (`SAO`) catalog cross-index (`starxindex-sao.dat`).
    Sao = 1,
}

/// Tycho-2 encoding multipliers matching Celestia's `StarNameDatabase`.
pub const TYC2_MULTIPLIER: CatalogNumber = 10_000;
/// Tycho-2 component multiplier matching Celestia's `StarNameDatabase`.
pub const TYC3_MULTIPLIER: CatalogNumber = 1_000_000_000;

/// Single mapping entry in a cross-index table (`catalog_number -> celestia_hip_index`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrossIndexEntry {
    /// Number in the external catalog (HD or SAO).
    pub catalog_number: CatalogNumber,
    /// Corresponding Celestia / Hipparcos catalog index.
    pub celestia_number: CatalogNumber,
}

/// Extended physical and orbital metadata attached to a [`Star`].
#[derive(Clone)]
pub struct StarDetails {
    /// Spectral and luminosity classification.
    pub spectral_class: StellarClass,
    /// `true` when this entry represents a gravitational barycenter rather than a luminous star.
    pub is_barycenter: bool,
    /// Effective surface temperature in Kelvin, if explicitly set.
    pub temperature: Option<f32>,
    /// Bolometric correction in magnitudes, if explicitly set.
    pub bolometric_correction: Option<f32>,
    /// Physical stellar radius in km, if explicitly set.
    pub radius_km: Option<f32>,
    /// Triaxial ellipsoid semi-axes in km, if explicitly set.
    pub semi_axes_km: Option<[f32; 3]>,
    /// Optional custom surface texture path.
    pub texture: Option<String>,
    /// Optional custom 3D mesh path.
    pub mesh: Option<String>,
    /// Optional `InfoURL`.
    pub info_url: Option<String>,
    /// Optional orbital trajectory around a parent barycenter/star.
    pub orbit: Option<Arc<dyn Orbit>>,
    /// Optional rotational orientation model.
    pub rotation_model: Option<Arc<dyn RotationModel>>,
    /// Optional catalog number of the parent barycenter or host star.
    pub orbit_barycenter: Option<CatalogNumber>,
    /// Catalog numbers of stars orbiting this star/barycenter.
    pub orbiting_stars: Vec<CatalogNumber>,
}

impl fmt::Debug for StarDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StarDetails")
            .field("spectral_class", &self.spectral_class)
            .field("is_barycenter", &self.is_barycenter)
            .field("temperature", &self.temperature)
            .field("bolometric_correction", &self.bolometric_correction)
            .field("radius_km", &self.radius_km)
            .field("semi_axes_km", &self.semi_axes_km)
            .field("texture", &self.texture)
            .field("mesh", &self.mesh)
            .field("info_url", &self.info_url)
            .field("has_orbit", &self.orbit.is_some())
            .field("has_rotation_model", &self.rotation_model.is_some())
            .field("orbit_barycenter", &self.orbit_barycenter)
            .field("orbiting_stars", &self.orbiting_stars)
            .finish()
    }
}

impl Default for StarDetails {
    fn default() -> Self {
        Self::for_spectral_class(StellarClass::default())
    }
}

impl StarDetails {
    /// Construct standard details for a star with the given [`StellarClass`].
    #[must_use]
    pub const fn for_spectral_class(spectral_class: StellarClass) -> Self {
        Self {
            spectral_class,
            is_barycenter: false,
            temperature: None,
            bolometric_correction: None,
            radius_km: None,
            semi_axes_km: None,
            texture: None,
            mesh: None,
            info_url: None,
            orbit: None,
            rotation_model: None,
            orbit_barycenter: None,
            orbiting_stars: Vec::new(),
        }
    }

    /// Construct details representing a non-luminous gravitational barycenter.
    #[must_use]
    pub const fn barycenter() -> Self {
        Self {
            spectral_class: StellarClass::new(
                crate::stellar_class::StarType::NormalStar,
                crate::stellar_class::SpectralClass::Unknown,
                StellarClass::SUBCLASS_UNKNOWN,
                crate::stellar_class::LuminosityClass::Unknown,
            ),
            is_barycenter: true,
            temperature: None,
            bolometric_correction: None,
            radius_km: None,
            semi_axes_km: None,
            texture: None,
            mesh: None,
            info_url: None,
            orbit: None,
            rotation_model: None,
            orbit_barycenter: None,
            orbiting_stars: Vec::new(),
        }
    }
}

/// A single star or stellar barycenter in [`StarDatabase`].
#[derive(Clone, Debug)]
pub struct Star {
    catalog_number: CatalogNumber,
    position: Vec3,
    abs_mag: f32,
    extinction: f32,
    details: StarDetails,
}

impl Star {
    /// Create a new [`Star`] with catalog number, position (light-years, ecliptic J2000),
    /// absolute magnitude, and [`StarDetails`].
    #[must_use]
    pub const fn new(
        catalog_number: CatalogNumber,
        position: Vec3,
        abs_mag: f32,
        details: StarDetails,
    ) -> Self {
        Self {
            catalog_number,
            position,
            abs_mag,
            extinction: 0.0,
            details,
        }
    }

    /// Catalog index number (HIP, Tycho-2 encoded, or auto-assigned).
    #[must_use]
    pub const fn catalog_number(&self) -> CatalogNumber {
        self.catalog_number
    }

    /// Position in Celestia ecliptic light-years.
    #[must_use]
    pub const fn position(&self) -> Vec3 {
        self.position
    }

    /// Update the star's position in ecliptic light-years.
    pub const fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }

    /// Absolute visual magnitude.
    #[must_use]
    pub const fn abs_mag(&self) -> f32 {
        self.abs_mag
    }

    /// Update absolute visual magnitude.
    pub const fn set_abs_mag(&mut self, abs_mag: f32) {
        self.abs_mag = abs_mag;
    }

    /// Interstellar extinction per light-year.
    #[must_use]
    pub const fn extinction(&self) -> f32 {
        self.extinction
    }

    /// Update interstellar extinction per light-year.
    pub const fn set_extinction(&mut self, extinction: f32) {
        self.extinction = extinction;
    }

    /// Borrow extended [`StarDetails`].
    #[must_use]
    pub const fn details(&self) -> &StarDetails {
        &self.details
    }

    /// Mutably borrow extended [`StarDetails`].
    pub const fn details_mut(&mut self) -> &mut StarDetails {
        &mut self.details
    }

    /// Convenience shortcut returning `self.details.spectral_class`.
    #[must_use]
    pub const fn spectral_class(&self) -> StellarClass {
        self.details.spectral_class
    }

    /// Return `true` if this entry is a barycenter.
    #[must_use]
    pub const fn is_barycenter(&self) -> bool {
        self.details.is_barycenter
    }

    /// Apparent visual magnitude as seen from `distance_ly` light-years, including extinction.
    #[must_use]
    pub fn apparent_magnitude(&self, distance_ly: f32) -> f32 {
        abs_to_app_mag(self.abs_mag, f64::from(distance_ly)) + self.extinction * distance_ly
    }

    /// Apparent visual irradiance (`W/m^2`-scaled) at `distance_ly` light-years, including extinction.
    ///
    /// Computes in `f64` logarithmic domain when extinction is present so extreme magnitudes
    /// (`-100..+120`) and extinction corrections remain finite and conservative (`#2776`).
    #[must_use]
    pub fn apparent_irradiance(&self, distance_ly: f32) -> f32 {
        if self.extinction == 0.0 {
            let km = light_years_to_kilometers_f32(distance_ly);
            return abs_mag_to_irradiance(self.abs_mag, km);
        }
        let app_mag = self.apparent_magnitude(distance_ly);
        let direct = mag_to_irradiance(app_mag);
        if self.extinction > 0.0 {
            let unextincted =
                abs_mag_to_irradiance(self.abs_mag, light_years_to_kilometers_f32(distance_ly));
            direct.min(unextincted)
        } else {
            direct
        }
    }
}

/// Star name, alias, Bayer/Flamsteed, and HD/SAO cross-index resolver (`FR-017`).
#[derive(Clone, Debug, Default)]
pub struct StarNameDatabase {
    /// Lowercased name -> catalog number.
    name_to_id: BTreeMap<String, CatalogNumber>,
    /// Catalog number -> ordered list of canonical names.
    id_to_names: BTreeMap<CatalogNumber, Vec<String>>,
    /// Sorted HD cross-index entries.
    hd_index: Vec<CrossIndexEntry>,
    /// Sorted SAO cross-index entries.
    sao_index: Vec<CrossIndexEntry>,
}

impl StarNameDatabase {
    /// Create an empty [`StarNameDatabase`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            name_to_id: BTreeMap::new(),
            id_to_names: BTreeMap::new(),
            hd_index: Vec::new(),
            sao_index: Vec::new(),
        }
    }

    /// Register a display name or alias for `catalog_number`.
    pub fn add(&mut self, catalog_number: CatalogNumber, name: &str) {
        if name.is_empty() {
            return;
        }
        let key = name.to_lowercase();
        self.name_to_id.entry(key).or_insert(catalog_number);
        let names = self.id_to_names.entry(catalog_number).or_default();
        if !names.iter().any(|existing| existing == name) {
            names.push(name.to_owned());
        }
    }

    /// Remove all registered names for `catalog_number`.
    pub fn erase(&mut self, catalog_number: CatalogNumber) {
        if let Some(names) = self.id_to_names.remove(&catalog_number) {
            for name in names {
                let key = name.to_lowercase();
                if self.name_to_id.get(&key) == Some(&catalog_number) {
                    self.name_to_id.remove(&key);
                }
            }
        }
    }

    /// Return all registered names for `catalog_number`.
    #[must_use]
    pub fn names_for(&self, catalog_number: CatalogNumber) -> &[String] {
        self.id_to_names
            .get(&catalog_number)
            .map_or(&[], Vec::as_slice)
    }

    /// Replace the cross-index table for `catalog`, sorting entries by external catalog number.
    pub fn set_cross_index(&mut self, catalog: StarCatalog, mut entries: Vec<CrossIndexEntry>) {
        entries.sort_by_key(|e| e.catalog_number);
        match catalog {
            StarCatalog::HenryDraper => self.hd_index = entries,
            StarCatalog::Sao => self.sao_index = entries,
        }
    }

    /// Number of entries in a cross-index table.
    #[must_use]
    pub fn cross_index_len(&self, catalog: StarCatalog) -> usize {
        match catalog {
            StarCatalog::HenryDraper => self.hd_index.len(),
            StarCatalog::Sao => self.sao_index.len(),
        }
    }

    /// Look up a Celestia/HIP catalog number given an external HD or SAO catalog number.
    #[must_use]
    pub fn search_cross_index(
        &self,
        catalog: StarCatalog,
        external_number: CatalogNumber,
    ) -> Option<CatalogNumber> {
        let table = match catalog {
            StarCatalog::HenryDraper => &self.hd_index,
            StarCatalog::Sao => &self.sao_index,
        };
        table
            .binary_search_by_key(&external_number, |e| e.catalog_number)
            .ok()
            .map(|idx| table[idx].celestia_number)
    }

    /// Reverse-lookup an external HD or SAO catalog number from a Celestia/HIP catalog number.
    #[must_use]
    pub fn cross_index(
        &self,
        catalog: StarCatalog,
        celestia_number: CatalogNumber,
    ) -> Option<CatalogNumber> {
        let table = match catalog {
            StarCatalog::HenryDraper => &self.hd_index,
            StarCatalog::Sao => &self.sao_index,
        };
        table
            .iter()
            .find(|e| e.celestia_number == celestia_number)
            .map(|e| e.catalog_number)
    }

    /// Resolve a star name, Bayer/Flamsteed designation, or catalog identifier
    /// (`#123`, `HIP 32349`, `TYC 1-2-3`, `HD 48915`, `SAO 151881`) to a catalog number.
    #[must_use]
    pub fn find_catalog_number_by_name(&self, name: &str) -> Option<CatalogNumber> {
        if name.is_empty() {
            return None;
        }

        if let Some(id) = self.find_by_name(name) {
            return Some(id);
        }
        if let Some(id) = parse_celestia_catalog_number(name) {
            return Some(id);
        }
        if let Some(id) = parse_simple_catalog_number(name, "HIP ") {
            return Some(id);
        }
        if let Some(id) = parse_tycho_catalog_number(name) {
            return Some(id);
        }
        if let Some(hd) = parse_simple_catalog_number(name, "HD ") {
            return self.search_cross_index(StarCatalog::HenryDraper, hd);
        }
        if let Some(sao) = parse_simple_catalog_number(name, "SAO ") {
            return self.search_cross_index(StarCatalog::Sao, sao);
        }

        // Fallback: try appending " A" component suffix
        let with_a = format!("{name} A");
        self.lookup_exact(&with_a)
    }

    fn lookup_exact(&self, name: &str) -> Option<CatalogNumber> {
        let id = self.name_to_id.get(&name.to_lowercase()).copied()?;
        (id != INVALID_INDEX).then_some(id)
    }

    fn find_by_name(&self, name: &str) -> Option<CatalogNumber> {
        if let Some(id) = self.lookup_exact(name) {
            return Some(id);
        }
        let (prefix, remainder) = name.split_once(' ')?;
        if prefix.is_empty() || remainder.is_empty() {
            return None;
        }
        if let Some(id) = self.find_flamsteed_or_variable(prefix, remainder) {
            return Some(id);
        }
        self.find_bayer(prefix, remainder)
    }

    fn find_flamsteed_or_variable(&self, prefix: &str, remainder: &str) -> Option<CatalogNumber> {
        if !is_flamsteed_or_variable(prefix) {
            return None;
        }
        let (abbrev, suffix) = parse_constellation(remainder);
        if abbrev.is_empty() || (!suffix.is_empty() && !suffix.starts_with(' ')) {
            return None;
        }
        let canonical = format!("{prefix} {abbrev}{suffix}");
        if let Some(id) = self.lookup_exact(&canonical) {
            return Some(id);
        }
        if suffix.is_empty() {
            let with_a = format!("{canonical} A");
            return self.lookup_exact(&with_a);
        }
        None
    }

    fn find_bayer(&self, prefix: &str, remainder: &str) -> Option<CatalogNumber> {
        let (letter, number) = parse_bayer_letter(prefix)?;
        let (abbrev, suffix) = parse_constellation(remainder);
        if abbrev.is_empty() || (!suffix.is_empty() && !suffix.starts_with(' ')) {
            return None;
        }

        if let Some(num) = number {
            let candidate = format!("{letter}{num} {abbrev}{suffix}");
            if let Some(id) = self.lookup_exact(&candidate) {
                return Some(id);
            }
            if suffix.is_empty() {
                return self.lookup_exact(&format!("{candidate} A"));
            }
            return None;
        }

        for candidate in [
            format!("{letter} {abbrev}{suffix}"),
            format!("{letter}1 {abbrev}{suffix}"),
        ] {
            if let Some(id) = self.lookup_exact(&candidate) {
                return Some(id);
            }
        }
        if suffix.is_empty() {
            for candidate in [
                format!("{letter} {abbrev} A"),
                format!("{letter}1 {abbrev} A"),
            ] {
                if let Some(id) = self.lookup_exact(&candidate) {
                    return Some(id);
                }
            }
        }
        None
    }
}

/// Complete in-memory star database combining binary `stars.dat`, `.stc` entries, and names.
#[derive(Clone, Debug, Default)]
pub struct StarDatabase {
    stars: BTreeMap<CatalogNumber, Star>,
    names: StarNameDatabase,
}

impl StarDatabase {
    /// Create an empty [`StarDatabase`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stars: BTreeMap::new(),
            names: StarNameDatabase::new(),
        }
    }

    /// Number of stars (including barycenters) stored in the database.
    #[must_use]
    pub fn len(&self) -> usize {
        self.stars.len()
    }

    /// Return `true` when the database contains no stars.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stars.is_empty()
    }

    /// Insert or replace a [`Star`] keyed by its [`Star::catalog_number`].
    pub fn insert(&mut self, star: Star) {
        self.stars.insert(star.catalog_number(), star);
    }

    /// Look up a star by catalog number.
    #[must_use]
    pub fn get(&self, catalog_number: CatalogNumber) -> Option<&Star> {
        self.stars.get(&catalog_number)
    }

    /// Mutably look up a star by catalog number.
    pub fn get_mut(&mut self, catalog_number: CatalogNumber) -> Option<&mut Star> {
        self.stars.get_mut(&catalog_number)
    }

    /// Look up a star by name, Bayer/Flamsteed designation, or HIP/HD/SAO/TYC identifier.
    #[must_use]
    pub fn find_by_name(&self, name: &str) -> Option<&Star> {
        let id = self.names.find_catalog_number_by_name(name)?;
        self.get(id)
    }

    /// Iterate over all stars in ascending catalog-number order.
    pub fn iter(&self) -> impl Iterator<Item = &Star> {
        self.stars.values()
    }

    /// Borrow the underlying [`StarNameDatabase`].
    #[must_use]
    pub const fn names(&self) -> &StarNameDatabase {
        &self.names
    }

    /// Mutably borrow the underlying [`StarNameDatabase`].
    pub const fn names_mut(&mut self) -> &mut StarNameDatabase {
        &mut self.names
    }
}

fn is_flamsteed_or_variable(prefix: &str) -> bool {
    const FIRST_NUMBERED_VARIABLE: u32 = 335;
    let bytes = prefix.as_bytes();
    match bytes.len() {
        0 => false,
        1 => (b'1'..=b'9').contains(&bytes[0]),
        2 => {
            let p0 = bytes[0];
            let p1 = bytes[1];
            (p0.is_ascii_digit() && p0 != b'0' && p1.is_ascii_digit())
                || (p0.is_ascii_alphabetic()
                    && p1.is_ascii_alphabetic()
                    && !p0.eq_ignore_ascii_case(&b'j')
                    && !p1.eq_ignore_ascii_case(&b'j')
                    && p1 >= p0)
        }
        _ => {
            let is_var = bytes[0].eq_ignore_ascii_case(&b'v');
            let digits = if is_var { &prefix[1..] } else { prefix };
            digits
                .parse::<u32>()
                .is_ok_and(|value| !is_var || value >= FIRST_NUMBERED_VARIABLE)
        }
    }
}

fn parse_bayer_letter(prefix: &str) -> Option<(&str, Option<u32>)> {
    let (letter_part, num_part) = match prefix.find(|c: char| c.is_ascii_digit()) {
        Some(pos) => {
            let num = prefix[pos..].parse::<u32>().ok()?;
            (&prefix[..pos], Some(num))
        }
        None => (prefix, None),
    };
    if letter_part.is_empty() {
        return None;
    }
    if let Some(greek) = canonical_greek_abbreviation(letter_part) {
        return Some((greek, num_part));
    }
    if letter_part.len() == 1 && letter_part.as_bytes()[0].is_ascii_alphabetic() {
        return Some((letter_part, num_part));
    }
    None
}

fn parse_celestia_catalog_number(name: &str) -> Option<CatalogNumber> {
    let rest = name.strip_prefix('#')?;
    let trimmed = rest.trim_end_matches([' ', '\t']);
    trimmed.parse::<CatalogNumber>().ok()
}

fn parse_simple_catalog_number(name: &str, prefix: &str) -> Option<CatalogNumber> {
    let head = name.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = name[prefix.len()..].trim_matches([' ', '\t']);
    rest.parse::<CatalogNumber>().ok()
}

fn parse_tycho_catalog_number(name: &str) -> Option<CatalogNumber> {
    const TYC_PREFIX: &str = "TYC ";
    const TYC1_MAX: CatalogNumber = 9999;
    const TYC2_MAX: CatalogNumber = 99999;
    const TYC3_MAX: CatalogNumber = 3;
    const TDSC_TYC3_MAX: CatalogNumber = 4;
    const TDSC_TYC1_MAX: CatalogNumber = 2907;

    let head = name.get(..TYC_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(TYC_PREFIX) {
        return None;
    }
    let rest = name[TYC_PREFIX.len()..].trim_matches([' ', '\t']);
    let mut parts = rest.split('-');
    let p1 = parts.next()?.parse::<CatalogNumber>().ok()?;
    let p2 = parts.next()?.parse::<CatalogNumber>().ok()?;
    let p3 = parts.next()?.parse::<CatalogNumber>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !(1..=TYC1_MAX).contains(&p1) || !(1..=TYC2_MAX).contains(&p2) {
        return None;
    }
    let valid_p3 = (1..=TYC3_MAX).contains(&p3) || (p3 == TDSC_TYC3_MAX && p1 <= TDSC_TYC1_MAX);
    if !valid_p3 {
        return None;
    }
    Some(p3 * TYC3_MULTIPLIER + p2 * TYC2_MULTIPLIER + p1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_common_bayer_flamsteed_hip_hd_sao_and_tycho_names() {
        let mut names = StarNameDatabase::new();
        names.add(32349, "Sirius");
        names.add(32349, "ALF CMa");
        names.add(32349, "9 CMa");
        names.add(71683, "Rigil Kentaurus");
        names.add(71683, "ALF Cen A");
        names.set_cross_index(
            StarCatalog::HenryDraper,
            vec![CrossIndexEntry {
                catalog_number: 48915,
                celestia_number: 32349,
            }],
        );
        names.set_cross_index(
            StarCatalog::Sao,
            vec![CrossIndexEntry {
                catalog_number: 151_881,
                celestia_number: 32349,
            }],
        );

        assert_eq!(names.find_catalog_number_by_name("Sirius"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("sirius"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("HIP 32349"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("#32349"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("HD 48915"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("SAO 151881"), Some(32349));
        assert_eq!(names.find_catalog_number_by_name("Alpha CMa"), Some(32349));
        assert_eq!(
            names.find_catalog_number_by_name("alpha Canis Majoris"),
            Some(32349)
        );
        assert_eq!(
            names.find_catalog_number_by_name("9 Canis Major"),
            Some(32349)
        );
        assert_eq!(
            names.find_catalog_number_by_name("Alpha Centauri"),
            Some(71683)
        );
        assert_eq!(
            names.find_catalog_number_by_name("TYC 123-456-1"),
            Some(TYC3_MULTIPLIER + 456 * TYC2_MULTIPLIER + 123)
        );
        assert_eq!(
            names.cross_index(StarCatalog::HenryDraper, 32349),
            Some(48915)
        );
    }
}
