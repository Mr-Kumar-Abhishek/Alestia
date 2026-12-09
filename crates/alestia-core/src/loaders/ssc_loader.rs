//! Solar System Catalog (`.ssc`) and multi-phase `Timeline` loader (`FR-019`).
//!
//! Matches Celestia's `src/celengine/solarsys.cpp`, handling `Body`, `Location`, and
//! `AltSurface` declarations with `Add`/`Replace`/`Modify` dispositions, rings, atmospheres,
//! reference frames, orbits, rotations, and multi-phase `Timeline` blocks.

use std::sync::Arc;

use alestia_astro::KM_PER_AU;
use alestia_engine::units::{get_julian_date, get_length, get_length_vec3};
use alestia_engine::{
    AltSurface, Atmosphere, Body, BodyClassification, CategoryObject, DataDisposition, Location,
    ReferenceFrameSpec, RingSystem, SolarSystemCatalog, Surface, Timeline, TimelinePhase,
    UserCategoryManager,
};
use alestia_ephem::{FixedOrbit, Orbit};
use alestia_math::DVec3;
use alestia_util::{AssociativeArray, Color, Parser, TokenType, Value};

use crate::loaders::{
    Diagnostic, LoaderError, apply_categories_from_hash, parse_elliptical_orbit,
    parse_rotation_model, split_colon_names,
};

const MAX_BODY_NAMES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SscItemKind {
    Body,
    Location,
    AltSurface,
}

struct SscHeader {
    line: usize,
    disposition: DataDisposition,
    kind: SscItemKind,
    names: Vec<String>,
    parent: String,
}

/// Load a `.ssc` solar-system catalog from UTF-8 text into `catalog` and `categories`.
///
/// Invalid individual entries (such as `Modify` on a missing body or an `AltSurface`/`Location`
/// referencing an absent parent) emit structured [`Diagnostic`] entries without aborting the file.
///
/// # Errors
/// Returns [`LoaderError`] on fatal `.ssc` syntax errors.
pub fn load_ssc(
    input: &str,
    catalog: &mut SolarSystemCatalog,
    categories: &mut UserCategoryManager,
    diagnostics: &mut Vec<Diagnostic>,
    domain: &str,
) -> Result<usize, LoaderError> {
    let mut parser = Parser::from_str(input);
    let mut applied = 0_usize;

    while parser.tokenizer_mut().next_token() != TokenType::End {
        let header = parse_ssc_header(&mut parser)?;
        let body_val = parser.read_value()?;
        let Value::Hash(params) = body_val else {
            return Err(LoaderError::InvalidFormat(format!(
                "line {}: expected '{{ ... }}' definition for '{}'",
                parser.tokenizer().line_number(),
                header.names.first().map_or("", String::as_str)
            )));
        };

        let ok = match header.kind {
            SscItemKind::Body => {
                apply_body_entry(&header, &params, catalog, categories, diagnostics, domain)
            }
            SscItemKind::Location => apply_location_entry(&header, &params, catalog, diagnostics),
            SscItemKind::AltSurface => {
                apply_alt_surface_entry(&header, &params, catalog, diagnostics)
            }
        };
        if ok {
            applied += 1;
        }
    }

    Ok(applied)
}

fn parse_ssc_header(parser: &mut Parser<'_>) -> Result<SscHeader, LoaderError> {
    let line = parser.tokenizer().line_number();
    let mut disposition = DataDisposition::Add;
    let mut kind = SscItemKind::Body;

    if let Some(word) = parser.tokenizer().name_value()
        && let Some(parsed) = DataDisposition::parse(word)
    {
        disposition = parsed;
        parser.tokenizer_mut().next_token();
    }

    if let Some(word) = parser.tokenizer().name_value() {
        kind = match word {
            "Body" => SscItemKind::Body,
            "Location" => SscItemKind::Location,
            "AltSurface" => SscItemKind::AltSurface,
            other => {
                return Err(LoaderError::InvalidFormat(format!(
                    "line {line}: unrecognized .ssc item type '{other}'"
                )));
            }
        };
        parser.tokenizer_mut().next_token();
    }

    let raw_name = parser
        .tokenizer()
        .string_value()
        .ok_or_else(|| LoaderError::InvalidFormat(format!("line {line}: expected object name")))?
        .to_owned();
    let names = split_colon_names(&raw_name, MAX_BODY_NAMES);
    if names.is_empty() {
        return Err(LoaderError::InvalidFormat(format!(
            "line {line}: object name cannot be empty"
        )));
    }

    parser.tokenizer_mut().next_token();
    let parent = parser
        .tokenizer()
        .string_value()
        .ok_or_else(|| LoaderError::InvalidFormat(format!("line {line}: expected parent name")))?
        .to_owned();

    Ok(SscHeader {
        line,
        disposition,
        kind,
        names,
        parent,
    })
}

fn apply_body_entry(
    header: &SscHeader,
    params: &AssociativeArray,
    catalog: &mut SolarSystemCatalog,
    categories: &mut UserCategoryManager,
    diagnostics: &mut Vec<Diagnostic>,
    domain: &str,
) -> bool {
    let primary = header.names.first().map_or("", String::as_str);
    let full_path = if header.parent.is_empty() {
        primary.to_owned()
    } else {
        format!("{}/{primary}", header.parent)
    };

    // Warn when a multi-segment parent path (e.g. "Sol/NonExistent") is missing in the catalog.
    if header.parent.contains('/') && !catalog.contains(&header.parent) {
        diagnostics.push(Diagnostic::warning(
            Some(header.line),
            format!("parent body '{}' not found for '{primary}'", header.parent),
        ));
    }

    let use_planet_units = !header.parent.contains('/');
    let mut body = match header.disposition {
        DataDisposition::Modify => {
            if let Some(existing) = catalog.get(&full_path) {
                existing.clone()
            } else {
                diagnostics.push(Diagnostic::warning(
                    Some(header.line),
                    format!("Modify requested for nonexistent body '{full_path}'"),
                ));
                return false;
            }
        }
        DataDisposition::Add | DataDisposition::Replace => {
            Body::new(header.names.clone(), header.parent.clone())
        }
    };

    apply_body_properties(
        &mut body,
        params,
        use_planet_units,
        header.line,
        diagnostics,
    );
    let obj_key = CategoryObject::Body(body.full_path());
    apply_categories_from_hash(params, &obj_key, categories, domain);
    catalog.insert(body);
    true
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "body physical parameters match Celestia f32 fields"
)]
fn apply_body_properties(
    body: &mut Body,
    params: &AssociativeArray,
    use_planet_units: bool,
    line: usize,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(class_str) = params.get_string("Class") {
        body.classification = BodyClassification::parse(class_str);
        if body.classification.defaults_unclickable() && params.get_bool("Clickable").is_none() {
            body.flags.clickable = false;
        }
    }
    if let Some(radius) = get_length(params, "Radius", 1.0, 1.0)
        && radius >= 0.0
    {
        body.radius_km = radius as f32;
    }
    if let Some(axes) = get_length_vec3(params, "SemiAxes", 1.0, 1.0) {
        body.semi_axes_km = Some([axes[0] as f32, axes[1] as f32, axes[2] as f32]);
    }
    if let Some(oblateness) = params.get_number("Oblateness") {
        body.oblateness = oblateness as f32;
    }
    if let Some(albedo) = params.get_number("Albedo") {
        body.albedo = Some(albedo as f32);
    }
    if let Some(mesh) = params.get_string("Mesh") {
        body.mesh = Some(mesh.to_owned());
    }
    if let Some(scale) = params.get_number("MeshScale") {
        body.mesh_scale = Some(scale as f32);
    }
    if let Some(url) = params.get_string("InfoURL") {
        body.info_url = Some(url.to_owned());
    }
    if let Some(visible) = params.get_bool("Visible") {
        body.flags.visible = visible;
    }
    if let Some(clickable) = params.get_bool("Clickable") {
        body.flags.clickable = clickable;
    }

    apply_surface_properties(&mut body.surface, params);

    if let Some(rings_hash) = params.get("Rings").and_then(Value::as_hash)
        && let Some(rings) = parse_rings(rings_hash)
    {
        body.rings = Some(rings);
    }
    if let Some(atmo_hash) = params.get("Atmosphere").and_then(Value::as_hash) {
        body.atmosphere = Some(parse_atmosphere(atmo_hash));
    }

    if let Some(timeline_val) = params.get("Timeline") {
        if let Some(phases_arr) = timeline_val.as_array() {
            if let Some(timeline) = parse_timeline(phases_arr, use_planet_units, line, diagnostics)
            {
                body.timeline = timeline;
            }
        } else {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                "Timeline must be an array of phase blocks",
            ));
        }
    } else if has_phase_properties(params) {
        let phase = parse_timeline_phase(params, use_planet_units);
        if phase.beginning < phase.ending {
            body.timeline = Timeline::single(phase);
        } else {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                "Beginning must precede Ending on body timeline",
            ));
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "surface shading parameters stored as f32 matching Celestia"
)]
fn apply_surface_properties(surface: &mut Surface, params: &AssociativeArray) {
    if let Some(c) = params.get_color("Color") {
        surface.color = Some(c);
    }
    if let Some(c) = params.get_color("SpecularColor") {
        surface.specular_color = Some(c);
    }
    if let Some(v) = params.get_number("SpecularPower") {
        surface.specular_power = Some(v as f32);
    }
    if let Some(c) = params.get_color("HazeColor") {
        surface.haze_color = Some(c);
    }
    if let Some(v) = params.get_number("HazeDensity") {
        surface.haze_density = Some(v as f32);
    }
    if let Some(s) = params.get_string("Texture") {
        surface.base_texture = Some(s.to_owned());
    }
    if let Some(s) = params.get_string("NightTexture") {
        surface.night_texture = Some(s.to_owned());
    }
    if let Some(s) = params.get_string("SpecularTexture") {
        surface.specular_texture = Some(s.to_owned());
    }
    if let Some(s) = params.get_string("NormalMap") {
        surface.normal_map = Some(s.to_owned());
    }
    if let Some(s) = params.get_string("BumpMap") {
        surface.bump_map = Some(s.to_owned());
    }
    if let Some(v) = params.get_number("BumpHeight") {
        surface.bump_height = Some(v as f32);
    }
    if let Some(s) = params.get_string("OverlayTexture") {
        surface.overlay_texture = Some(s.to_owned());
    }
    if let Some(b) = params.get_bool("BlendTexture") {
        surface.blend_texture = b;
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "ring radii stored as f32 km matching Celestia"
)]
fn parse_rings(hash: &AssociativeArray) -> Option<RingSystem> {
    let inner = get_length(hash, "Inner", 1.0, 1.0)? as f32;
    let outer = get_length(hash, "Outer", 1.0, 1.0)? as f32;
    if inner < 0.0 || outer <= inner {
        return None;
    }
    Some(RingSystem {
        inner_radius_km: inner,
        outer_radius_km: outer,
        color: hash.get_color("Color").unwrap_or(Color::WHITE),
        texture: hash.get_string("Texture").map(str::to_owned),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "atmosphere scattering parameters stored as f32 matching Celestia"
)]
fn parse_atmosphere(hash: &AssociativeArray) -> Atmosphere {
    Atmosphere {
        height_km: get_length(hash, "Height", 1.0, 1.0).unwrap_or(0.0) as f32,
        lower_color: hash.get_color("Lower"),
        upper_color: hash.get_color("Upper"),
        sky_color: hash.get_color("Sky"),
        sunset_color: hash.get_color("Sunset"),
        mie_coeff: hash.get_number("Mie").map(|v| v as f32),
        mie_asymmetry: hash.get_number("MieAsymmetry").map(|v| v as f32),
        mie_scale_height_km: get_length(hash, "MieScaleHeight", 1.0, 1.0).map(|v| v as f32),
        rayleigh_coeff: hash
            .get_vec3("Rayleigh")
            .map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]),
        rayleigh_scale_height_km: get_length(hash, "RayleighScaleHeight", 1.0, 1.0)
            .map(|v| v as f32),
        absorption_coeff: hash
            .get_vec3("Absorption")
            .map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]),
        cloud_height_km: get_length(hash, "CloudHeight", 1.0, 1.0).map(|v| v as f32),
        cloud_speed: hash.get_number("CloudSpeed").map(|v| v as f32),
        cloud_map: hash.get_string("CloudMap").map(str::to_owned),
        cloud_normal_map: hash.get_string("CloudNormalMap").map(str::to_owned),
    }
}

fn has_phase_properties(params: &AssociativeArray) -> bool {
    [
        "Beginning",
        "Ending",
        "OrbitFrame",
        "BodyFrame",
        "EllipticalOrbit",
        "CustomOrbit",
        "SampledTrajectory",
        "SampledOrbit",
        "FixedPosition",
        "UniformRotation",
        "PrecessingRotation",
        "FixedRotation",
    ]
    .iter()
    .any(|key| params.get(key).is_some())
}

fn parse_timeline(
    phases_arr: &[Value],
    use_planet_units: bool,
    line: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Timeline> {
    let mut timeline = Timeline::new();
    let mut prev_ending = f64::NEG_INFINITY;

    for (idx, item) in phases_arr.iter().enumerate() {
        let Some(phase_hash) = item.as_hash() else {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                format!("Timeline phase #{idx} is not a property block"),
            ));
            return None;
        };
        let mut phase = parse_timeline_phase(phase_hash, use_planet_units);
        if idx > 0 && phase.beginning.is_infinite() && phase.beginning.is_sign_negative() {
            phase.beginning = prev_ending;
        }
        prev_ending = phase.ending;
        if !timeline.append_phase(phase) {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                format!("Timeline phase #{idx} has invalid or overlapping time span"),
            ));
            return None;
        }
    }

    (timeline.phase_count() > 0).then_some(timeline)
}

fn parse_timeline_phase(params: &AssociativeArray, use_planet_units: bool) -> TimelinePhase {
    let beginning = get_julian_date(params, "Beginning").unwrap_or(f64::NEG_INFINITY);
    let ending = get_julian_date(params, "Ending").unwrap_or(f64::INFINITY);

    let orbit_frame = params
        .get("OrbitFrame")
        .and_then(Value::as_hash)
        .map_or_else(ReferenceFrameSpec::default, parse_reference_frame);
    let body_frame = params
        .get("BodyFrame")
        .and_then(Value::as_hash)
        .map_or_else(ReferenceFrameSpec::default, parse_reference_frame);

    let orbit: Option<Arc<dyn Orbit>> = params
        .get("EllipticalOrbit")
        .and_then(Value::as_hash)
        .and_then(|h| parse_elliptical_orbit(h, use_planet_units))
        .or_else(|| {
            let default_scale = if use_planet_units { KM_PER_AU } else { 1.0 };
            let pos = get_length_vec3(params, "FixedPosition", 1.0, default_scale)?;
            Some(
                Arc::new(FixedOrbit::new(DVec3::new(pos[0], pos[1], pos[2]), None))
                    as Arc<dyn Orbit>,
            )
        });

    let custom_orbit = params.get_string("CustomOrbit").map(str::to_owned);
    let sampled_trajectory = params
        .get("SampledTrajectory")
        .and_then(Value::as_hash)
        .and_then(|h| h.get_string("Source"))
        .or_else(|| params.get_string("SampledOrbit"))
        .map(str::to_owned);

    let rotation = parse_rotation_model(params);

    TimelinePhase {
        beginning,
        ending,
        orbit_frame,
        body_frame,
        orbit,
        rotation,
        custom_orbit,
        sampled_trajectory,
    }
}

fn parse_reference_frame(frame_hash: &AssociativeArray) -> ReferenceFrameSpec {
    if let Some(sub) = frame_hash.get("EclipticJ2000").and_then(Value::as_hash) {
        return ReferenceFrameSpec::EclipticJ2000 {
            center: sub.get_string("Center").map(str::to_owned),
        };
    }
    if let Some(sub) = frame_hash.get("EquatorJ2000").and_then(Value::as_hash) {
        return ReferenceFrameSpec::EquatorJ2000 {
            center: sub.get_string("Center").map(str::to_owned),
        };
    }
    if let Some(sub) = frame_hash.get("MeanEquator").and_then(Value::as_hash) {
        return ReferenceFrameSpec::MeanEquator {
            center: sub.get_string("Center").map(str::to_owned),
            object: sub.get_string("Object").map(str::to_owned),
        };
    }
    if let Some(sub) = frame_hash.get("BodyFixed").and_then(Value::as_hash) {
        return ReferenceFrameSpec::BodyFixed {
            center: sub.get_string("Center").map(str::to_owned),
        };
    }
    if let Some(sub) = frame_hash.get("TwoVector").and_then(Value::as_hash) {
        let primary_axis = sub
            .get("Primary")
            .and_then(Value::as_hash)
            .and_then(|p| p.get_string("Axis"))
            .map(str::to_owned);
        let secondary_axis = sub
            .get("Secondary")
            .and_then(Value::as_hash)
            .and_then(|s| s.get_string("Axis"))
            .map(str::to_owned);
        return ReferenceFrameSpec::TwoVector {
            center: sub.get_string("Center").map(str::to_owned),
            primary_axis,
            secondary_axis,
        };
    }
    if frame_hash.get("Universal").is_some() {
        return ReferenceFrameSpec::Universal;
    }
    ReferenceFrameSpec::default()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "location size and importance stored as f32 matching Celestia"
)]
fn apply_location_entry(
    header: &SscHeader,
    params: &AssociativeArray,
    catalog: &mut SolarSystemCatalog,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let Some(parent) = catalog.get_mut(&header.parent) else {
        diagnostics.push(Diagnostic::warning(
            Some(header.line),
            format!(
                "Location '{}' references unknown parent body '{}'",
                header.names.first().map_or("", String::as_str),
                header.parent
            ),
        ));
        return false;
    };

    let long_lat_alt = params.get_vec3("LongLat").unwrap_or([0.0, 0.0, 0.0]);
    let loc = Location {
        name: header.names.first().cloned().unwrap_or_default(),
        parent: header.parent.clone(),
        long_lat_alt,
        size_km: params.get_number("Size").unwrap_or(1.0) as f32,
        importance: params.get_number("Importance").unwrap_or(-1.0) as f32,
        feature_type: params.get_string("Type").unwrap_or("XX").to_owned(),
        label_color: params.get_color("LabelColor"),
    };

    if header.disposition == DataDisposition::Replace {
        parent
            .locations
            .retain(|existing| !existing.name.eq_ignore_ascii_case(&loc.name));
    }
    parent.locations.push(loc);
    true
}

fn apply_alt_surface_entry(
    header: &SscHeader,
    params: &AssociativeArray,
    catalog: &mut SolarSystemCatalog,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let Some(parent) = catalog.get_mut(&header.parent) else {
        diagnostics.push(Diagnostic::warning(
            Some(header.line),
            format!(
                "AltSurface '{}' references unknown parent body '{}'",
                header.names.first().map_or("", String::as_str),
                header.parent
            ),
        ));
        return false;
    };

    let surf_name = header.names.first().cloned().unwrap_or_default();
    let mut surface = if header.disposition == DataDisposition::Modify {
        parent
            .alt_surfaces
            .get(&surf_name)
            .map_or_else(Surface::default, |alt| alt.surface.clone())
    } else {
        Surface::default()
    };
    apply_surface_properties(&mut surface, params);
    parent.alt_surfaces.insert(
        surf_name.clone(),
        AltSurface {
            name: surf_name,
            surface,
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use alestia_astro::J2000;

    use super::*;

    #[test]
    fn loads_planets_rings_atmospheres_locations_and_alt_surfaces() -> Result<(), String> {
        let ssc = r#"
        "Earth" "Sol"
        {
            Class "planet"
            Texture "earth.*"
            NightTexture "earthnight.*"
            Radius 6378.137
            Oblateness 0.00335
            Albedo 0.30
            Category [ "Inner Planets" "Habitable" ]
            Atmosphere
            {
                Height 60
                Lower [ 0.43 0.52 0.65 ]
                Upper [ 0.26 0.47 0.84 ]
                Mie 0.001
                MieAsymmetry -0.25
                MieScaleHeight 12
                Rayleigh [ 0.00025 0.00055 0.0015 ]
                CloudHeight 7
                CloudSpeed 65
                CloudMap "earth-clouds.*"
            }
            EllipticalOrbit
            {
                Period 1.0
                SemiMajorAxis 1.0
                Eccentricity 0.0167
            }
            UniformRotation
            {
                Period 23.9344694
                Inclination 23.4392911
            }
        }

        AltSurface "limit of knowledge" "Sol/Earth"
        {
            Texture "earth-lok.*"
        }

        Location "Greenwich" "Sol/Earth"
        {
            LongLat [ 0.0 51.4778 0.0 ]
            Size 10
            Importance 50
            Type "City"
        }

        "Saturn" "Sol"
        {
            Class "planet"
            Radius 60268
            Rings
            {
                Inner 74500
                Outer 140220
                Texture "saturn-rings.png"
                Color [ 0.9 0.85 0.75 ]
            }
        }
        "#;

        let mut catalog = SolarSystemCatalog::new();
        let mut cats = UserCategoryManager::new();
        let mut diags = Vec::new();
        let count = load_ssc(ssc, &mut catalog, &mut cats, &mut diags, "solarsys")
            .map_err(|e| e.to_string())?;
        assert_eq!(count, 4);
        assert!(diags.is_empty());

        let earth = catalog.get("Sol/Earth").ok_or("missing Earth")?;
        assert_eq!(earth.classification, BodyClassification::Planet);
        assert!((earth.radius_km - 6378.137).abs() < 1e-3);
        assert_eq!(earth.surface.base_texture.as_deref(), Some("earth.*"));
        assert!(earth.alt_surfaces.contains_key("limit of knowledge"));
        assert_eq!(earth.locations.len(), 1);
        assert_eq!(earth.locations[0].name, "Greenwich");
        let atmo = earth.atmosphere.as_ref().ok_or("missing Atmosphere")?;
        assert!((atmo.height_km - 60.0).abs() < 1e-4);
        assert_eq!(atmo.cloud_map.as_deref(), Some("earth-clouds.*"));
        assert_eq!(earth.timeline.phase_count(), 1);
        assert!(
            earth
                .timeline
                .find_phase(J2000)
                .and_then(|p| p.orbit.as_ref())
                .is_some()
        );

        let saturn = catalog.get("Sol/Saturn").ok_or("missing Saturn")?;
        let rings = saturn.rings.as_ref().ok_or("missing Rings")?;
        assert!((rings.inner_radius_km - 74_500.0).abs() < 1e-3);
        assert!((rings.outer_radius_km - 140_220.0).abs() < 1e-3);

        let inner_cat = cats.find("Inner Planets");
        assert!(cats.is_in_category(&CategoryObject::Body(String::from("Sol/Earth")), inner_cat));
        Ok(())
    }

    #[test]
    fn loads_multi_phase_timeline_and_warns_on_invalid_modify() -> Result<(), String> {
        let ssc = r#"
        "Cassini" "Sol"
        {
            Class "spacecraft"
            Radius 0.003
            Timeline
            [
                {
                    Beginning "1997-10-15T08:43:00Z"
                    Ending "2004-07-01T00:00:00Z"
                    OrbitFrame { EclipticJ2000 { Center "Sol" } }
                    SampledTrajectory { Source "cassini-cruise.xyzv" }
                }
                {
                    Ending "2017-09-15T11:55:00Z"
                    OrbitFrame { EquatorJ2000 { Center "Sol/Saturn" } }
                    BodyFrame { BodyFixed { Center "Sol/Saturn" } }
                    CustomOrbit "cassini-saturn"
                }
            ]
        }

        Modify "Nonexistent" "Sol"
        {
            Radius 100
        }

        Location "Orphan" "Sol/MissingPlanet"
        {
            LongLat [ 0 0 0 ]
        }
        "#;

        let mut catalog = SolarSystemCatalog::new();
        let mut cats = UserCategoryManager::new();
        let mut diags = Vec::new();
        let count = load_ssc(ssc, &mut catalog, &mut cats, &mut diags, "spacecraft")
            .map_err(|e| e.to_string())?;
        assert_eq!(count, 1);
        assert_eq!(diags.len(), 2);

        let cassini = catalog.get("Sol/Cassini").ok_or("missing Cassini")?;
        assert_eq!(cassini.timeline.phase_count(), 2);
        let phases = cassini.timeline.phases();
        assert_eq!(
            phases[0].sampled_trajectory.as_deref(),
            Some("cassini-cruise.xyzv")
        );
        assert_eq!(phases[1].custom_orbit.as_deref(), Some("cassini-saturn"));
        assert_eq!(
            phases[1].body_frame,
            ReferenceFrameSpec::BodyFixed {
                center: Some(String::from("Sol/Saturn"))
            }
        );

        // FixedPosition, PrecessingRotation, TwoVector frame, Modify existing body
        let extra = r#"
        "Probe" "Sol"
        {
            Class "invisible"
            SemiAxes [ 1 2 3 ]
            Mesh "probe.cmod"
            MeshScale 2.5
            InfoURL "https://example.org/probe"
            OrbitFrame { TwoVector { Center "Sol" Primary { Axis "x" } Secondary { Axis "y" } } }
            BodyFrame { MeanEquator { Center "Sol" Object "Sol/Earth" } }
            FixedPosition [ 1.0 0.0 0.0 ]
            PrecessingRotation { Period 12.0 PrecessionPeriod 100.0 }
        }
        Modify "Probe" "Sol"
        {
            Visible false
            Clickable true
            FixedRotation { MeridianAngle 45.0 }
        }
        "#;
        let extra_count = load_ssc(extra, &mut catalog, &mut cats, &mut diags, "extra")
            .map_err(|e| e.to_string())?;
        assert_eq!(extra_count, 2);
        let probe = catalog.get("Sol/Probe").ok_or("missing Probe")?;
        assert!(!probe.flags.visible);
        assert!(probe.flags.clickable);
        assert_eq!(probe.mesh.as_deref(), Some("probe.cmod"));
        Ok(())
    }
}
