//! Solar system body hierarchy, atmospheres, rings, surfaces, and locations (`FR-019`).
//!
//! Matches Celestia's `Body`, `Surface`, `Atmosphere`, `RingSystem`, `Location`,
//! and `SolarSystem` structures (`src/celengine/body.h`, `location.h`, `solarsys.h`).

use std::collections::BTreeMap;

use alestia_util::Color;

use crate::timeline::Timeline;

/// Physical classification of a solar-system [`Body`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BodyClassification {
    /// Major planet (`"planet"`).
    Planet,
    /// Dwarf planet (`"dwarfplanet"`).
    DwarfPlanet,
    /// Natural satellite (`"moon"`).
    Moon,
    /// Minor moon (`"minormoon"`).
    MinorMoon,
    /// Asteroid (`"asteroid"`).
    Asteroid,
    /// Comet (`"comet"`).
    Comet,
    /// Spacecraft (`"spacecraft"`).
    Spacecraft,
    /// Invisible reference barycenter/point (`"invisible"`).
    Invisible,
    /// Surface feature (`"surfacefeature"`).
    SurfaceFeature,
    /// Multi-part component (`"component"`).
    Component,
    /// Diffuse dust/gas cloud (`"diffuse"`).
    Diffuse,
    /// Unclassified or omitted (`"unknown"`).
    #[default]
    Unknown,
}

impl BodyClassification {
    /// Parse a case-insensitive `.ssc` `Class` string.
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "planet" => Self::Planet,
            "dwarfplanet" => Self::DwarfPlanet,
            "moon" => Self::Moon,
            "minormoon" => Self::MinorMoon,
            "asteroid" => Self::Asteroid,
            "comet" => Self::Comet,
            "spacecraft" => Self::Spacecraft,
            "invisible" => Self::Invisible,
            "surfacefeature" => Self::SurfaceFeature,
            "component" => Self::Component,
            "diffuse" => Self::Diffuse,
            _ => Self::Unknown,
        }
    }

    /// Return `true` when objects of this class default to unclickable (matching Celestia).
    #[must_use]
    pub const fn defaults_unclickable(self) -> bool {
        matches!(self, Self::Invisible | Self::Diffuse)
    }
}

/// Planetary surface texture and shading parameters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    /// Base diffuse color tint.
    pub color: Option<Color>,
    /// Specular reflection color.
    pub specular_color: Option<Color>,
    /// Specular power exponent.
    pub specular_power: Option<f32>,
    /// Haze color.
    pub haze_color: Option<Color>,
    /// Haze density factor.
    pub haze_density: Option<f32>,
    /// Base diffuse texture filename.
    pub base_texture: Option<String>,
    /// Night-side emissive texture filename.
    pub night_texture: Option<String>,
    /// Specular mask texture filename.
    pub specular_texture: Option<String>,
    /// Normal map texture filename.
    pub normal_map: Option<String>,
    /// Bump map texture filename.
    pub bump_map: Option<String>,
    /// Bump map height scale.
    pub bump_height: Option<f32>,
    /// Overlay texture filename.
    pub overlay_texture: Option<String>,
    /// `true` if base texture should be blended with color.
    pub blend_texture: bool,
}

/// Named alternate surface definition (`AltSurface "name" "parent"`).
#[derive(Clone, Debug, PartialEq)]
pub struct AltSurface {
    /// Alternate surface name.
    pub name: String,
    /// Surface parameters.
    pub surface: Surface,
}

/// Planetary ring system parameters (`Rings { ... }`).
#[derive(Clone, Debug, PartialEq)]
pub struct RingSystem {
    /// Inner ring radius in km.
    pub inner_radius_km: f32,
    /// Outer ring radius in km.
    pub outer_radius_km: f32,
    /// Ring tint color.
    pub color: Color,
    /// Optional ring texture path.
    pub texture: Option<String>,
}

/// Atmospheric scattering and cloud deck parameters (`Atmosphere { ... }`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atmosphere {
    /// Nominal atmosphere height in km.
    pub height_km: f32,
    /// Lower atmosphere horizon tint color.
    pub lower_color: Option<Color>,
    /// Upper atmosphere sky tint color.
    pub upper_color: Option<Color>,
    /// Sky dome tint color.
    pub sky_color: Option<Color>,
    /// Sunset scattering color.
    pub sunset_color: Option<Color>,
    /// Mie scattering coefficient.
    pub mie_coeff: Option<f32>,
    /// Mie Henyey–Greenstein asymmetry factor `g`.
    pub mie_asymmetry: Option<f32>,
    /// Mie scale height in km.
    pub mie_scale_height_km: Option<f32>,
    /// Rayleigh scattering RGB coefficients.
    pub rayleigh_coeff: Option<[f32; 3]>,
    /// Rayleigh scale height in km.
    pub rayleigh_scale_height_km: Option<f32>,
    /// Atmospheric absorption RGB coefficients.
    pub absorption_coeff: Option<[f32; 3]>,
    /// Cloud deck altitude in km.
    pub cloud_height_km: Option<f32>,
    /// Cloud deck wind speed in km/h.
    pub cloud_speed: Option<f32>,
    /// Cloud deck texture path.
    pub cloud_map: Option<String>,
    /// Cloud deck normal map path.
    pub cloud_normal_map: Option<String>,
}

/// Named surface [`Location`] feature attached to a [`Body`].
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    /// Display name of the location.
    pub name: String,
    /// Parent body path.
    pub parent: String,
    /// Planetographic `[longitude_deg, latitude_deg, altitude_km]`.
    pub long_lat_alt: [f64; 3],
    /// Feature diameter/size in km.
    pub size_km: f32,
    /// Importance threshold for label display.
    pub importance: f32,
    /// Feature type code (e.g. `"AA"`, `"CR"`, `"City"`, `"Capital"`).
    pub feature_type: String,
    /// Optional label color override.
    pub label_color: Option<Color>,
}

/// Visibility and interaction flags for a [`Body`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyFlags {
    /// Whether the body is rendered.
    pub visible: bool,
    /// Whether the body can be picked/selected.
    pub clickable: bool,
    /// Whether the body's orbit path is visible by default.
    pub visible_as_point: bool,
}

impl Default for BodyFlags {
    fn default() -> Self {
        Self {
            visible: true,
            clickable: true,
            visible_as_point: true,
        }
    }
}

/// A solar-system body (planet, moon, asteroid, comet, spacecraft, or barycenter).
#[derive(Clone, Debug)]
pub struct Body {
    /// Primary name (and optional `:`-delimited aliases).
    pub names: Vec<String>,
    /// Canonical slash-delimited parent path (e.g. `"Sol"`, `"Sol/Earth"`).
    pub parent: String,
    /// Physical classification.
    pub classification: BodyClassification,
    /// Mean or equatorial radius in km.
    pub radius_km: f32,
    /// Optional triaxial ellipsoid semi-axes in km.
    pub semi_axes_km: Option<[f32; 3]>,
    /// Polar flattening (`0.0` = sphere).
    pub oblateness: f32,
    /// Geometric albedo (`0.0..=1.0`).
    pub albedo: Option<f32>,
    /// Primary surface properties.
    pub surface: Surface,
    /// Named alternate surfaces (`AltSurface`).
    pub alt_surfaces: BTreeMap<String, AltSurface>,
    /// Optional planetary ring system.
    pub rings: Option<RingSystem>,
    /// Optional planetary atmosphere.
    pub atmosphere: Option<Atmosphere>,
    /// Optional 3D mesh filename (`.cmod`/`.3ds`).
    pub mesh: Option<String>,
    /// Optional uniform mesh scale factor.
    pub mesh_scale: Option<f32>,
    /// Optional `InfoURL`.
    pub info_url: Option<String>,
    /// Visibility/pickability flags.
    pub flags: BodyFlags,
    /// Multi-phase orbital and rotational [`Timeline`].
    pub timeline: Timeline,
    /// Surface [`Location`] entries attached to this body.
    pub locations: Vec<Location>,
}

impl Body {
    /// Construct a new [`Body`] with default parameters.
    #[must_use]
    pub fn new(names: Vec<String>, parent: impl Into<String>) -> Self {
        Self {
            names,
            parent: parent.into(),
            classification: BodyClassification::Unknown,
            radius_km: 1.0,
            semi_axes_km: None,
            oblateness: 0.0,
            albedo: None,
            surface: Surface::default(),
            alt_surfaces: BTreeMap::new(),
            rings: None,
            atmosphere: None,
            mesh: None,
            mesh_scale: None,
            info_url: None,
            flags: BodyFlags::default(),
            timeline: Timeline::new(),
            locations: Vec::new(),
        }
    }

    /// Primary display name of the body.
    #[must_use]
    pub fn primary_name(&self) -> &str {
        self.names.first().map_or("", String::as_str)
    }

    /// Canonical slash-delimited full path (`"<parent>/<primary_name>"`).
    #[must_use]
    pub fn full_path(&self) -> String {
        if self.parent.is_empty() {
            self.primary_name().to_owned()
        } else {
            format!("{}/{}", self.parent, self.primary_name())
        }
    }
}

/// Collection of loaded solar-system bodies indexed by canonical path.
#[derive(Clone, Debug, Default)]
pub struct SolarSystemCatalog {
    bodies: BTreeMap<String, Body>,
}

impl SolarSystemCatalog {
    /// Create an empty [`SolarSystemCatalog`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bodies: BTreeMap::new(),
        }
    }

    /// Total number of bodies stored in the catalog.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    /// Return `true` if no bodies are loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    /// Insert or replace a [`Body`] keyed by its normalized full path.
    pub fn insert(&mut self, body: Body) {
        let key = normalize_path(&body.full_path());
        self.bodies.insert(key, body);
    }

    /// Look up a body by slash-delimited path (case-insensitive, e.g. `"Sol/Earth/Moon"`).
    #[must_use]
    pub fn get(&self, path: &str) -> Option<&Body> {
        self.bodies.get(&normalize_path(path))
    }

    /// Mutably look up a body by slash-delimited path (case-insensitive).
    pub fn get_mut(&mut self, path: &str) -> Option<&mut Body> {
        self.bodies.get_mut(&normalize_path(path))
    }

    /// Check whether a body exists at `path` (case-insensitive).
    #[must_use]
    pub fn contains(&self, path: &str) -> bool {
        self.bodies.contains_key(&normalize_path(path))
    }

    /// Iterate over all loaded bodies.
    pub fn iter(&self) -> impl Iterator<Item = &Body> {
        self.bodies.values()
    }
}

fn normalize_path(path: &str) -> String {
    path.trim_matches('/').to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_body_classifications_and_catalog_lookup() -> Result<(), String> {
        assert_eq!(
            BodyClassification::parse("Planet"),
            BodyClassification::Planet
        );
        assert_eq!(
            BodyClassification::parse("dwarfplanet"),
            BodyClassification::DwarfPlanet
        );
        assert!(BodyClassification::Invisible.defaults_unclickable());
        assert!(!BodyClassification::Planet.defaults_unclickable());

        let mut catalog = SolarSystemCatalog::new();
        let mut earth = Body::new(vec![String::from("Earth")], "Sol");
        earth.classification = BodyClassification::Planet;
        earth.radius_km = 6378.137;
        catalog.insert(earth);

        let found = catalog.get("sol/earth").ok_or("missing Sol/Earth")?;
        assert_eq!(found.primary_name(), "Earth");
        assert_eq!(found.full_path(), "Sol/Earth");
        Ok(())
    }
}
