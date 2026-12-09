//! Binary star database (`stars.dat`), `starnames.dat`, HD/SAO cross-index, and `.stc`
//! star catalog loaders (`FR-017`, `FR-018`).
//!
//! Matches Celestia's `StarDatabaseBuilder` (`src/celengine/stardbbuilder.cpp`) and
//! `StarNameDatabase` (`src/celengine/starname.cpp`).

use alestia_astro::{
    DEG_PER_HRA, J2000_OBLIQUITY, KM_PER_LY, app_to_abs_mag, equatorial_to_celestial_cart,
};
use alestia_engine::units::{get_angle, get_length, get_length_vec3};
use alestia_engine::{
    AUTO_STAR_CATALOG_START, CatalogNumber, CategoryObject, CrossIndexEntry, DataDisposition,
    INVALID_INDEX, Star, StarCatalog, StarDatabase, StarDetails, StarNameDatabase, StellarClass,
    UserCategoryManager, bolometric_correction_from_temperature,
};
use alestia_math::{DVec3, Vec3, rad_to_deg, x_rotation};
use alestia_util::{AssociativeArray, BinaryReader, Parser, TokenType, Value};

use crate::loaders::{
    Diagnostic, LoaderError, apply_categories_from_hash, parse_elliptical_orbit,
    parse_rotation_model, split_colon_names,
};

/// Magic bytes for binary `stars.dat` files.
pub const STARSDAT_MAGIC: &[u8; 8] = b"CELSTARS";
/// Supported `stars.dat` V1 format version.
pub const STARSDAT_VERSION_V1: u16 = 0x0100;
/// Supported `stars.dat` V2 format version.
pub const STARSDAT_VERSION_V2: u16 = 0x0200;
/// Magic bytes for binary `starxindex-*.dat` cross-index files.
pub const CROSSINDEX_MAGIC: &[u8; 8] = b"CELINDEX";
/// Supported cross-index binary version.
pub const CROSSINDEX_VERSION: u16 = 0x0100;

/// Maximum binary star records accepted in a single `stars.dat` file (OOM protection).
pub const MAX_BINARY_STARS: usize = 10_000_000;
/// Maximum names stored per star entry in `.stc` files.
pub const MAX_STAR_NAMES: usize = 10;
/// Minimum distance (light-years) at which `AppMag` conversion is valid.
const VALID_APPMAG_DISTANCE_THRESHOLD: f32 = 1e-5;

/// Load stars from a binary `stars.dat` buffer into `star_db`.
///
/// Supports both V1 (`0x0100`) and V2 (`0x0200`) packed [`StellarClass`] formats.
/// Returns the number of stars successfully inserted.
///
/// # Errors
/// Returns [`LoaderError`] on bad magic, unsupported version, excessive record count, or truncation.
pub fn load_stars_dat(
    bytes: &[u8],
    star_db: &mut StarDatabase,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<usize, LoaderError> {
    let mut reader = BinaryReader::new(bytes);
    let magic = reader.read_bytes(8)?;
    if magic != STARSDAT_MAGIC {
        return Err(LoaderError::InvalidFormat(String::from(
            "bad magic header in stars.dat (expected 'CELSTARS')",
        )));
    }
    let version = reader.read_le_u16()?;
    if version != STARSDAT_VERSION_V1 && version != STARSDAT_VERSION_V2 {
        return Err(LoaderError::InvalidFormat(format!(
            "unsupported stars.dat version 0x{version:04x}"
        )));
    }

    let star_count = reader.read_le_u32()? as usize;
    if star_count > MAX_BINARY_STARS {
        return Err(LoaderError::ResourceLimitExceeded {
            resource: "stars.dat records",
            count: star_count,
            limit: MAX_BINARY_STARS,
        });
    }

    let mut loaded = 0_usize;
    for _ in 0..star_count {
        let cat_no = reader.read_le_u32()?;
        let x = reader.read_le_f32()?;
        let y = reader.read_le_f32()?;
        let z = reader.read_le_f32()?;
        let abs_mag_raw = reader.read_le_i16()?;
        let packed_spec = reader.read_le_u16()?;

        let unpacked = if version == STARSDAT_VERSION_V1 {
            StellarClass::unpack_v1(packed_spec)
        } else {
            StellarClass::unpack_v2(packed_spec)
        };

        let Some(spectral_class) = unpacked else {
            diagnostics.push(Diagnostic::error(
                None,
                format!("bad spectral type 0x{packed_spec:04x} in stars.dat for star #{cat_no}"),
            ));
            continue;
        };

        let abs_mag = f32::from(abs_mag_raw) / 256.0;
        let star = Star::new(
            cat_no,
            Vec3::new(x, y, z),
            abs_mag,
            StarDetails::for_spectral_class(spectral_class),
        );
        star_db.insert(star);
        loaded += 1;
    }

    Ok(loaded)
}

/// Load star names from a `starnames.dat` text buffer (`<hip>:<name1>:<name2>...`).
///
/// Returns the number of name entries added.
///
/// # Errors
/// Returns [`LoaderError::InvalidFormat`] if a non-comment line has an invalid catalog number.
pub fn load_star_names(input: &str, name_db: &mut StarNameDatabase) -> Result<usize, LoaderError> {
    let mut added = 0_usize;
    for (idx, raw_line) in input.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((num_part, names_part)) = line.split_once(':') else {
            // Bare catalog number line with no names is allowed in upstream StarNameReader
            if line.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            return Err(LoaderError::InvalidFormat(format!(
                "starnames.dat line {}: expected '<catalog_number>:<names>'",
                idx + 1
            )));
        };
        let cat_no = num_part.parse::<CatalogNumber>().map_err(|_| {
            LoaderError::InvalidFormat(format!(
                "starnames.dat line {}: invalid catalog number '{num_part}'",
                idx + 1
            ))
        })?;
        for name in names_part.split(':') {
            if !name.is_empty() {
                name_db.add(cat_no, name);
                added += 1;
            }
        }
    }
    Ok(added)
}

/// Load a binary HD or SAO cross-index (`starxindex-*.dat`, `CELINDEX` v0x0100) into `name_db`.
///
/// Returns the number of cross-index records loaded.
///
/// # Errors
/// Returns [`LoaderError`] on bad magic, unsupported version, or partial trailing record.
pub fn load_cross_index(
    bytes: &[u8],
    catalog: StarCatalog,
    name_db: &mut StarNameDatabase,
) -> Result<usize, LoaderError> {
    let mut reader = BinaryReader::new(bytes);
    let magic = reader.read_bytes(8)?;
    if magic != CROSSINDEX_MAGIC {
        return Err(LoaderError::InvalidFormat(String::from(
            "bad header for cross index (expected 'CELINDEX')",
        )));
    }
    let version = reader.read_le_u16()?;
    if version != CROSSINDEX_VERSION {
        return Err(LoaderError::InvalidFormat(format!(
            "unsupported cross index version 0x{version:04x}"
        )));
    }

    let remaining = reader.remaining();
    if !remaining.is_multiple_of(8) {
        return Err(LoaderError::InvalidFormat(format!(
            "cross index has truncated trailing record ({remaining} payload bytes)"
        )));
    }

    let record_count = remaining / 8;
    if record_count > MAX_BINARY_STARS {
        return Err(LoaderError::ResourceLimitExceeded {
            resource: "cross-index records",
            count: record_count,
            limit: MAX_BINARY_STARS,
        });
    }

    let mut entries = Vec::with_capacity(record_count);
    for _ in 0..record_count {
        let catalog_number = reader.read_le_u32()?;
        let celestia_number = reader.read_le_u32()?;
        entries.push(CrossIndexEntry {
            catalog_number,
            celestia_number,
        });
    }

    name_db.set_cross_index(catalog, entries);
    Ok(record_count)
}

struct StcHeader {
    line: usize,
    disposition: DataDisposition,
    is_star: bool,
    catalog_number: CatalogNumber,
    names: Vec<String>,
}

/// Stateful loader for `.stc` star catalogs tracking auto-assigned catalog numbers.
#[derive(Debug)]
pub struct StcLoaderState {
    next_auto_id: CatalogNumber,
    pending_barycenters: Vec<(CatalogNumber, CatalogNumber)>,
}

impl Default for StcLoaderState {
    fn default() -> Self {
        Self::new()
    }
}

impl StcLoaderState {
    /// Create a fresh `.stc` loader state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_auto_id: AUTO_STAR_CATALOG_START,
            pending_barycenters: Vec::new(),
        }
    }

    /// Link all deferred `OrbitBarycenter` parent-child edges on `star_db`.
    pub fn resolve_barycenters(&mut self, star_db: &mut StarDatabase) {
        for (star_id, barycenter_id) in self.pending_barycenters.drain(..) {
            if let Some(star) = star_db.get_mut(star_id) {
                star.details_mut().orbit_barycenter = Some(barycenter_id);
            }
            if let Some(bary) = star_db.get_mut(barycenter_id) {
                let list = &mut bary.details_mut().orbiting_stars;
                if !list.contains(&star_id) {
                    list.push(star_id);
                }
            }
        }
    }
}

/// Load a `.stc` star catalog from UTF-8 text into `star_db` and `categories`.
///
/// Returns the number of star/barycenter entries applied.
///
/// # Errors
/// Returns [`LoaderError`] on fatal `.stc` syntax errors.
pub fn load_stc(
    input: &str,
    star_db: &mut StarDatabase,
    categories: &mut UserCategoryManager,
    state: &mut StcLoaderState,
    diagnostics: &mut Vec<Diagnostic>,
    domain: &str,
) -> Result<usize, LoaderError> {
    let mut parser = Parser::from_str(input);
    let mut applied = 0_usize;

    while parser.tokenizer_mut().next_token() != TokenType::End {
        let mut header = parse_stc_header(&mut parser)?;
        parser.tokenizer_mut().push_back();
        let val = parser.read_value()?;
        let Value::Hash(star_data) = val else {
            return Err(LoaderError::InvalidFormat(format!(
                "line {}: expected '{{ ... }}' star definition",
                parser.tokenizer().line_number()
            )));
        };

        if header.disposition != DataDisposition::Add
            && header.catalog_number == INVALID_INDEX
            && let Some(first_name) = header.names.first()
            && let Some(found_id) = star_db.names().find_catalog_number_by_name(first_name)
        {
            header.catalog_number = found_id;
        }

        let exists =
            header.catalog_number != INVALID_INDEX && star_db.get(header.catalog_number).is_some();

        if !exists {
            if header.disposition == DataDisposition::Modify {
                diagnostics.push(Diagnostic::error(
                    Some(header.line),
                    "Modify requested for nonexistent star",
                ));
                continue;
            }
            if header.catalog_number == INVALID_INDEX {
                header.catalog_number = state.next_auto_id;
                state.next_auto_id = state.next_auto_id.saturating_sub(1);
            }
        }

        if apply_stc_entry(&header, &star_data, star_db, state, diagnostics) {
            apply_categories_from_hash(
                &star_data,
                &CategoryObject::Star(header.catalog_number),
                categories,
                domain,
            );
            if !header.names.is_empty() {
                star_db.names_mut().erase(header.catalog_number);
                for name in &header.names {
                    star_db.names_mut().add(header.catalog_number, name);
                }
            }
            applied += 1;
        }
    }

    state.resolve_barycenters(star_db);
    Ok(applied)
}

fn parse_stc_header(parser: &mut Parser<'_>) -> Result<StcHeader, LoaderError> {
    let line = parser.tokenizer().line_number();
    let mut disposition = DataDisposition::Add;
    let mut is_star = true;
    let mut catalog_number = INVALID_INDEX;
    let mut names = Vec::new();

    if let Some(name) = parser.tokenizer().name_value()
        && let Some(parsed_disp) = DataDisposition::parse(name)
    {
        disposition = parsed_disp;
        parser.tokenizer_mut().next_token();
    }

    if let Some(name) = parser.tokenizer().name_value() {
        match name {
            "Star" => {
                is_star = true;
                parser.tokenizer_mut().next_token();
            }
            "Barycenter" => {
                is_star = false;
                parser.tokenizer_mut().next_token();
            }
            other => {
                return Err(LoaderError::InvalidFormat(format!(
                    "line {line}: unrecognized .stc object type '{other}'"
                )));
            }
        }
    }

    if let Some(num) = parser.tokenizer().number_i64() {
        if let Ok(cat) = u32::try_from(num) {
            catalog_number = cat;
        }
        parser.tokenizer_mut().next_token();
    } else if parser.tokenizer().number_f64().is_some() {
        return Err(LoaderError::InvalidFormat(format!(
            "line {line}: invalid non-integer star catalog number"
        )));
    }

    if let Some(name_str) = parser.tokenizer().string_value() {
        names = split_colon_names(name_str, MAX_STAR_NAMES);
        parser.tokenizer_mut().next_token();
    } else if catalog_number == INVALID_INDEX {
        return Err(LoaderError::InvalidFormat(format!(
            "line {line}: .stc entry missing both name and catalog number"
        )));
    }

    Ok(StcHeader {
        line,
        disposition,
        is_star,
        catalog_number,
        names,
    })
}

fn apply_stc_entry(
    header: &StcHeader,
    star_data: &AssociativeArray,
    star_db: &mut StarDatabase,
    state: &mut StcLoaderState,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let existing = star_db.get(header.catalog_number).cloned();
    let is_modify = header.disposition == DataDisposition::Modify;

    let Some(mut details) = resolve_star_details(header, star_data, existing.as_ref(), diagnostics)
    else {
        return false;
    };

    let barycenter_id = resolve_barycenter_ref(star_data, star_db, header.line, diagnostics);
    let orbit = star_data
        .get("EllipticalOrbit")
        .and_then(Value::as_hash)
        .and_then(|h| parse_elliptical_orbit(h, true));

    let Some(position) = resolve_star_position(
        header,
        star_data,
        existing.as_ref(),
        barycenter_id,
        star_db,
        diagnostics,
    ) else {
        return false;
    };

    let distance = position.length();
    let Some((abs_mag, extinction)) =
        resolve_star_magnitudes(header, star_data, existing.as_ref(), distance, diagnostics)
    else {
        return false;
    };

    apply_custom_star_details(header, star_data, &mut details, diagnostics);
    if let Some(orb) = orbit {
        details.orbit = Some(orb);
    }
    if let Some(bary_id) = barycenter_id {
        state
            .pending_barycenters
            .push((header.catalog_number, bary_id));
    }

    let mut star = if is_modify {
        let Some(mut prev) = existing else {
            return false;
        };
        prev.set_position(position);
        prev.set_abs_mag(abs_mag);
        if let Some(ext) = extinction {
            prev.set_extinction(ext);
        }
        *prev.details_mut() = details;
        prev
    } else {
        let mut created = Star::new(header.catalog_number, position, abs_mag, details);
        if let Some(ext) = extinction {
            created.set_extinction(ext);
        }
        created
    };

    if let Some(url) = star_data.get_string("InfoURL") {
        star.details_mut().info_url = Some(url.to_owned());
    }
    star_db.insert(star);
    true
}

fn resolve_star_details(
    header: &StcHeader,
    star_data: &AssociativeArray,
    existing: Option<&Star>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<StarDetails> {
    let spectral_str = star_data.get_string("SpectralType");
    if !header.is_star {
        if spectral_str.is_some() {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "ignoring SpectralType on Barycenter",
            ));
        }
        return Some(StarDetails::barycenter());
    }

    if let Some(spec) = spectral_str {
        let parsed = StellarClass::parse(spec);
        let mut details = if header.disposition == DataDisposition::Modify {
            existing.map_or_else(
                || StarDetails::for_spectral_class(parsed),
                |s| s.details().clone(),
            )
        } else {
            StarDetails::for_spectral_class(parsed)
        };
        details.spectral_class = parsed;
        details.is_barycenter = false;
        return Some(details);
    }

    if header.disposition == DataDisposition::Modify
        && let Some(prev) = existing
        && !prev.is_barycenter()
    {
        return Some(prev.details().clone());
    }

    diagnostics.push(Diagnostic::error(
        Some(header.line),
        "missing SpectralType on Star",
    ));
    None
}

fn resolve_barycenter_ref(
    star_data: &AssociativeArray,
    star_db: &StarDatabase,
    line: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<CatalogNumber> {
    let val = star_data.get("OrbitBarycenter")?;
    match val {
        Value::Number(_) => {
            let num = star_data.get_i64("OrbitBarycenter")?;
            u32::try_from(num).ok()
        }
        Value::String(name) => {
            let found = star_db.names().find_catalog_number_by_name(name);
            if found.is_none() {
                diagnostics.push(Diagnostic::warning(
                    Some(line),
                    format!("OrbitBarycenter '{name}' not found"),
                ));
            }
            found
        }
        _ => None,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Star positions in Celestia are stored as f32 ecliptic light-years"
)]
fn resolve_star_position(
    header: &StcHeader,
    star_data: &AssociativeArray,
    existing: Option<&Star>,
    barycenter_id: Option<CatalogNumber>,
    star_db: &StarDatabase,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec3> {
    let ra_opt = get_angle(star_data, "RA", DEG_PER_HRA, 1.0);
    let dec_opt = get_angle(star_data, "Dec", 1.0, 1.0);
    let dist_opt = get_length(star_data, "Distance", KM_PER_LY, KM_PER_LY);

    let count = usize::from(ra_opt.is_some())
        + usize::from(dec_opt.is_some())
        + usize::from(dist_opt.is_some());

    if count == 3 {
        let ra = ra_opt?;
        let dec = dec_opt?;
        let dist = dist_opt?;
        let p = equatorial_to_celestial_cart(ra, dec, dist);
        return Some(Vec3::new(p.x as f32, p.y as f32, p.z as f32));
    }

    if count > 0 {
        if header.disposition != DataDisposition::Modify {
            diagnostics.push(Diagnostic::error(
                Some(header.line),
                "incomplete set of coordinates RA/Dec/Distance specified",
            ));
            return None;
        }
        let prev = existing?;
        let p = prev.position();
        let rot = x_rotation(J2000_OBLIQUITY);
        let v = rot * DVec3::new(f64::from(p.x), -f64::from(p.z), f64::from(p.y));
        let norm = v.length().max(1e-12);
        let dist = dist_opt.unwrap_or(norm);
        let ra = ra_opt.unwrap_or_else(|| rad_to_deg(v.y.atan2(v.x)) / DEG_PER_HRA);
        let dec = dec_opt.unwrap_or_else(|| rad_to_deg((v.z / norm).clamp(-1.0, 1.0).asin()));
        let updated = equatorial_to_celestial_cart(ra, dec, dist);
        return Some(Vec3::new(
            updated.x as f32,
            updated.y as f32,
            updated.z as f32,
        ));
    }

    if let Some(bary_id) = barycenter_id
        && let Some(bary) = star_db.get(bary_id)
    {
        return Some(bary.position());
    }

    if let Some(prev) = existing {
        return Some(prev.position());
    }

    diagnostics.push(Diagnostic::error(
        Some(header.line),
        "no position or OrbitBarycenter specified for star",
    ));
    None
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "stellar magnitudes are stored as f32 matching Celestia"
)]
fn resolve_star_magnitudes(
    header: &StcHeader,
    star_data: &AssociativeArray,
    existing: Option<&Star>,
    distance: f32,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<(f32, Option<f32>)> {
    let abs_opt = star_data.get_number("AbsMag").map(|v| v as f32);
    let app_opt = star_data.get_number("AppMag").map(|v| v as f32);

    if !header.is_star {
        if abs_opt.is_some() {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "AbsMag ignored on Barycenter",
            ));
        }
        if app_opt.is_some() {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "AppMag ignored on Barycenter",
            ));
        }
        return Some((30.0, None));
    }

    let mut extinction = star_data.get_number("Extinction").map(|v| v as f32);
    if extinction.is_some() && distance < VALID_APPMAG_DISTANCE_THRESHOLD {
        diagnostics.push(Diagnostic::warning(
            Some(header.line),
            "Extinction ignored for stars close to the origin",
        ));
        extinction = None;
    }

    if let Some(abs_mag) = abs_opt {
        if app_opt.is_some() {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "AppMag ignored when AbsMag is supplied",
            ));
        }
        return Some((abs_mag, extinction.map(|e| e / distance)));
    }

    if let Some(app_mag) = app_opt {
        if distance < VALID_APPMAG_DISTANCE_THRESHOLD {
            diagnostics.push(Diagnostic::error(
                Some(header.line),
                "AppMag cannot be used close to the origin",
            ));
            return None;
        }
        let ext_total = extinction.unwrap_or_else(|| {
            if header.disposition == DataDisposition::Modify {
                existing.map_or(0.0, |s| s.extinction() * distance)
            } else {
                0.0
            }
        });
        let abs_mag = app_to_abs_mag(app_mag, f64::from(distance)) - ext_total;
        return Some((abs_mag, extinction.map(|e| e / distance)));
    }

    if header.disposition == DataDisposition::Modify
        && let Some(prev) = existing
        && !prev.is_barycenter()
    {
        return Some((prev.abs_mag(), extinction.map(|e| e / distance)));
    }

    diagnostics.push(Diagnostic::error(
        Some(header.line),
        "no magnitude defined for star",
    ));
    None
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "star physical properties stored as f32 matching Celestia StarDetails"
)]
fn apply_custom_star_details(
    header: &StcHeader,
    star_data: &AssociativeArray,
    details: &mut StarDetails,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(mesh) = star_data.get_string("Mesh") {
        if header.is_star {
            details.mesh = Some(mesh.to_owned());
        } else {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "Mesh is ignored on Barycenters",
            ));
        }
    }
    if let Some(tex) = star_data.get_string("Texture") {
        if header.is_star {
            details.texture = Some(tex.to_owned());
        } else {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "Texture is ignored on Barycenters",
            ));
        }
    }
    if let Some(rot) = parse_rotation_model(star_data) {
        details.rotation_model = Some(rot);
    }
    if let Some(axes) = get_length_vec3(star_data, "SemiAxes", 1.0, 1.0) {
        if !header.is_star {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "SemiAxes is ignored on Barycenters",
            ));
        } else if axes[0] >= 0.0 && axes[1] >= 0.0 && axes[2] >= 0.0 {
            details.semi_axes_km = Some([axes[0] as f32, axes[1] as f32, axes[2] as f32]);
        }
    }
    if let Some(radius) = get_length(star_data, "Radius", 1.0, 1.0) {
        if !header.is_star {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "Radius is ignored on Barycenters",
            ));
        } else if radius >= 0.0 {
            details.radius_km = Some(radius as f32);
        }
    }
    let explicit_bc = star_data.get_number("BoloCorrection").map(|v| v as f32);
    if let Some(bc) = explicit_bc
        && header.is_star
    {
        details.bolometric_correction = Some(bc);
    }
    if let Some(temp) = star_data.get_number("Temperature") {
        if !header.is_star {
            diagnostics.push(Diagnostic::warning(
                Some(header.line),
                "Temperature is ignored on Barycenters",
            ));
        } else if temp > 0.0 {
            details.temperature = Some(temp as f32);
            if explicit_bc.is_none()
                && let Some(bc) = bolometric_correction_from_temperature(temp)
            {
                details.bolometric_correction = Some(bc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alestia_engine::{LuminosityClass, SpectralClass, StarType};
    use alestia_util::BinaryWriter;

    use super::*;

    fn build_stars_dat_v1(entries: &[(u32, [f32; 3], i16, u16)]) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_bytes(STARSDAT_MAGIC);
        w.write_le_u16(STARSDAT_VERSION_V1);
        #[expect(clippy::cast_possible_truncation, reason = "small test slice")]
        w.write_le_u32(entries.len() as u32);
        for &(cat, pos, mag, spec) in entries {
            w.write_le_u32(cat);
            w.write_le_f32(pos[0]);
            w.write_le_f32(pos[1]);
            w.write_le_f32(pos[2]);
            w.write_bytes(&mag.to_le_bytes());
            w.write_le_u16(spec);
        }
        w.into_inner()
    }

    fn build_cross_index(entries: &[(u32, u32)]) -> Vec<u8> {
        let mut w = BinaryWriter::new();
        w.write_bytes(CROSSINDEX_MAGIC);
        w.write_le_u16(CROSSINDEX_VERSION);
        for &(ext, cel) in entries {
            w.write_le_u32(ext);
            w.write_le_u32(cel);
        }
        w.into_inner()
    }

    #[test]
    fn loads_stars_dat_names_and_cross_indices_for_sirius() -> Result<(), String> {
        let sirius_spec = StellarClass::parse("A1V").pack_v1();
        let alfa_cen_a_spec = StellarClass::parse("G2V").pack_v1();
        let alfa_cen_b_spec = StellarClass::parse("K1V").pack_v1();
        let dat = build_stars_dat_v1(&[
            (32349, [-1.61, 8.07, -2.47], 363, sirius_spec),
            (71683, [-1.64, -1.36, -3.82], 1121, alfa_cen_a_spec),
            (71681, [-1.64, -1.36, -3.82], 1462, alfa_cen_b_spec),
        ]);

        let mut db = StarDatabase::new();
        let mut diags = Vec::new();
        let loaded = load_stars_dat(&dat, &mut db, &mut diags).map_err(|e| e.to_string())?;
        assert_eq!(loaded, 3);
        assert!(diags.is_empty());

        let names_txt =
            "# Star names\n32349:Sirius:ALF CMa:9 CMa\n71683:Rigil Kentaurus:ALF Cen A\n";
        let name_count = load_star_names(names_txt, db.names_mut()).map_err(|e| e.to_string())?;
        assert_eq!(name_count, 5);

        let hd_bytes = build_cross_index(&[(48915, 32349)]);
        let sao_bytes = build_cross_index(&[(151_881, 32349)]);
        load_cross_index(&hd_bytes, StarCatalog::HenryDraper, db.names_mut())
            .map_err(|e| e.to_string())?;
        load_cross_index(&sao_bytes, StarCatalog::Sao, db.names_mut())
            .map_err(|e| e.to_string())?;

        for query in ["HIP 32349", "Sirius", "Alpha CMa", "HD 48915", "SAO 151881"] {
            let star = db
                .find_by_name(query)
                .ok_or_else(|| format!("missing {query}"))?;
            assert_eq!(star.catalog_number(), 32349, "query={query}");
            assert_eq!(star.spectral_class().spectral_class(), SpectralClass::A);
            assert_eq!(star.spectral_class().subclass(), 1);
            assert_eq!(star.spectral_class().luminosity_class(), LuminosityClass::V);
        }

        // Port upstream test/data/nearstars.stc
        let nearstars = r#"
        Modify 71683 # ALF Cen A
        {
            Category [ "Nearby stars" "Centaur group" ]
        }

        Modify 71681 # ALF cen B
        {
            Category "Nearby stars"
        }
        "#;
        let mut cats = UserCategoryManager::new();
        let mut state = StcLoaderState::new();
        let stc_applied = load_stc(
            nearstars,
            &mut db,
            &mut cats,
            &mut state,
            &mut diags,
            "nearstars",
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(stc_applied, 2);
        let nearby_id = cats.find("Nearby stars");
        let centaur_id = cats.find("Centaur group");
        assert!(nearby_id.is_valid());
        assert!(centaur_id.is_valid());
        assert!(cats.is_in_category(&CategoryObject::Star(71683), nearby_id));
        assert!(cats.is_in_category(&CategoryObject::Star(71683), centaur_id));
        assert!(cats.is_in_category(&CategoryObject::Star(71681), nearby_id));
        Ok(())
    }

    #[test]
    fn loads_stc_barycenter_and_binary_orbit() -> Result<(), String> {
        let stc = r#"
        Barycenter "Alpha Cen AB"
        {
            RA 219.902
            Dec -60.834
            Distance 4.365
        }

        Add Star 71683 "Rigil Kentaurus:ALF Cen A"
        {
            OrbitBarycenter "Alpha Cen AB"
            SpectralType "G2V"
            AppMag -0.01
            Temperature 5790
            EllipticalOrbit
            {
                Period 79.914
                SemiMajorAxis 11.2
                Eccentricity 0.5179
                Inclination 79.205
                AscendingNode 204.85
                ArgOfPericenter 231.65
                MeanAnomaly 0.0
            }
        }
        "#;

        let mut db = StarDatabase::new();
        let mut cats = UserCategoryManager::new();
        let mut state = StcLoaderState::new();
        let mut diags = Vec::new();
        let count = load_stc(stc, &mut db, &mut cats, &mut state, &mut diags, "test")
            .map_err(|e| e.to_string())?;
        assert_eq!(count, 2);

        let bary = db
            .find_by_name("Alpha Cen AB")
            .ok_or("missing barycenter")?;
        assert!(bary.is_barycenter());
        assert_eq!(bary.details().orbiting_stars, vec![71683]);

        let star = db.get(71683).ok_or("missing 71683")?;
        assert_eq!(star.details().orbit_barycenter, Some(bary.catalog_number()));
        assert!(star.details().orbit.is_some());
        assert_eq!(star.spectral_class().star_type(), StarType::NormalStar);
        assert!(star.details().bolometric_correction.is_some());
        Ok(())
    }

    #[test]
    fn rejects_truncated_stars_dat_and_partial_cross_index() {
        let mut db = StarDatabase::new();
        let mut diags = Vec::new();
        assert!(load_stars_dat(b"CELSTARS", &mut db, &mut diags).is_err());

        let mut bad_xindex = Vec::new();
        bad_xindex.extend_from_slice(CROSSINDEX_MAGIC);
        bad_xindex.extend_from_slice(&CROSSINDEX_VERSION.to_le_bytes());
        bad_xindex.extend_from_slice(&[1, 2, 3]);
        assert!(load_cross_index(&bad_xindex, StarCatalog::HenryDraper, db.names_mut()).is_err());

        // V2 stars.dat, partial polar coordinate Modify, and custom details
        let mut w2 = BinaryWriter::new();
        w2.write_bytes(STARSDAT_MAGIC);
        w2.write_le_u16(STARSDAT_VERSION_V2);
        w2.write_le_u32(1);
        w2.write_le_u32(500);
        w2.write_le_f32(3.0);
        w2.write_le_f32(4.0);
        w2.write_le_f32(0.0);
        w2.write_bytes(&512_i16.to_le_bytes());
        w2.write_le_u16(StellarClass::parse("Y0").pack_v2());
        let v2_count = load_stars_dat(&w2.into_inner(), &mut db, &mut diags);
        assert_eq!(v2_count, Ok(1));
        assert_eq!(
            db.get(500).map(|s| s.spectral_class().spectral_class()),
            Some(SpectralClass::Y)
        );

        let modify_stc = r#"
        Modify 500
        {
            Distance 10.0
            Radius 70000
            SemiAxes [ 70000 70000 68000 ]
            Texture "browndwarf.*"
            Mesh "star.cmod"
            InfoURL "https://example.org/y0"
            BoloCorrection -1.5
            UniformRotation { Period 10.0 }
        }
        Modify 999999 { AbsMag 5.0 }
        "#;
        let mut cats = UserCategoryManager::new();
        let mut state = StcLoaderState::new();
        let applied = load_stc(modify_stc, &mut db, &mut cats, &mut state, &mut diags, "v2");
        assert_eq!(applied, Ok(1));
        if let Some(updated) = db.get(500) {
            assert!((updated.position().length() - 10.0).abs() < 1e-3);
            assert_eq!(updated.details().texture.as_deref(), Some("browndwarf.*"));
            assert_eq!(updated.details().mesh.as_deref(), Some("star.cmod"));
            assert!(updated.details().rotation_model.is_some());
        }
    }
}
