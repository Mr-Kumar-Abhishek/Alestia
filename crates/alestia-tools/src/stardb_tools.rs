//! Star catalog and cross-index binary compilers (`stardb`, `xindex`) (`FR-046`, `US-S12-02`).

use std::fmt::Write as _;

use alestia_core::loaders::star_loader::{
    CROSSINDEX_MAGIC, CROSSINDEX_VERSION, MAX_BINARY_STARS, STARSDAT_MAGIC, STARSDAT_VERSION_V1,
    STARSDAT_VERSION_V2, StcLoaderState, load_cross_index, load_stars_dat, load_stc,
};
use alestia_engine::{
    CatalogNumber, CrossIndexEntry, StarCatalog, StarDatabase, StarNameDatabase, StellarClass,
    UserCategoryManager,
};
use alestia_math::Vec3;
use alestia_util::BinaryWriter;

use crate::error::ToolError;

/// Binary `stars.dat` format revision (`0x0100` V1 or `0x0200` V2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StarDbVersion {
    /// Legacy V1 (`0x0100`) packed spectral class.
    V1,
    /// Modern V2 (`0x0200`) packed spectral class (supports `WO` and `Y` spectral classes).
    #[default]
    V2,
}

/// Single star record compiled into a binary `stars.dat` file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarBinaryRecord {
    /// Celestia/Hipparcos catalog index.
    pub catalog_number: CatalogNumber,
    /// Ecliptic J2000 position in light-years.
    pub position: Vec3,
    /// Absolute visual magnitude (quantized to fixed-point `1/256` mag).
    pub abs_mag: f32,
    /// Spectral and luminosity classification.
    pub spectral_class: StellarClass,
}

/// Encode [`StarBinaryRecord`] entries into a binary `CELSTARS` (`stars.dat`) buffer (`stardb`).
///
/// Records are sorted deterministically by [`StarBinaryRecord::catalog_number`].
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] if the record count exceeds [`MAX_BINARY_STARS`].
pub fn write_stars_dat(
    records: &[StarBinaryRecord],
    version: StarDbVersion,
) -> Result<Vec<u8>, ToolError> {
    if records.len() > MAX_BINARY_STARS {
        return Err(ToolError::InvalidArgument(format!(
            "star record count {} exceeds safety cap {MAX_BINARY_STARS}",
            records.len()
        )));
    }

    let mut sorted = records.to_vec();
    sorted.sort_by_key(|r| r.catalog_number);

    let count_u32 = u32::try_from(sorted.len())
        .map_err(|_| ToolError::InvalidArgument(String::from("star count exceeds u32")))?;

    let mut writer = BinaryWriter::new();
    writer.write_bytes(STARSDAT_MAGIC);
    let raw_version = match version {
        StarDbVersion::V1 => STARSDAT_VERSION_V1,
        StarDbVersion::V2 => STARSDAT_VERSION_V2,
    };
    writer.write_le_u16(raw_version);
    writer.write_le_u32(count_u32);

    for rec in &sorted {
        writer.write_le_u32(rec.catalog_number);
        writer.write_le_f32(rec.position.x);
        writer.write_le_f32(rec.position.y);
        writer.write_le_f32(rec.position.z);
        let mag_fixed = quantize_abs_mag(rec.abs_mag);
        writer.write_bytes(&mag_fixed.to_le_bytes());
        let packed = match version {
            StarDbVersion::V1 => rec.spectral_class.pack_v1(),
            StarDbVersion::V2 => rec.spectral_class.pack_v2(),
        };
        writer.write_le_u16(packed);
    }

    Ok(writer.into_inner())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped f64 scaled by 256 fits strictly within i16::MIN..=i16::MAX"
)]
fn quantize_abs_mag(abs_mag: f32) -> i16 {
    let scaled = (f64::from(abs_mag) * 256.0)
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX));
    scaled as i16
}

/// Compile a `.stc` star catalog text buffer into a binary `CELSTARS` (`stars.dat`) payload.
///
/// Non-luminous barycenters are omitted from the binary star table, matching Celestia's `stardb`.
///
/// # Errors
/// Returns [`ToolError::Loader`] on fatal `.stc` syntax errors or [`ToolError::InvalidArgument`]
/// if serialization fails.
pub fn compile_stc_to_stars_dat(
    stc_text: &str,
    version: StarDbVersion,
) -> Result<Vec<u8>, ToolError> {
    let mut star_db = StarDatabase::new();
    let mut categories = UserCategoryManager::new();
    let mut state = StcLoaderState::new();
    let mut diagnostics = Vec::new();
    let _ = load_stc(
        stc_text,
        &mut star_db,
        &mut categories,
        &mut state,
        &mut diagnostics,
        "",
    )?;
    state.resolve_barycenters(&mut star_db);

    let records: Vec<StarBinaryRecord> = star_db
        .iter()
        .filter(|star| !star.is_barycenter())
        .map(|star| StarBinaryRecord {
            catalog_number: star.catalog_number(),
            position: star.position(),
            abs_mag: star.abs_mag(),
            spectral_class: star.spectral_class(),
        })
        .collect();

    write_stars_dat(&records, version)
}

/// Decode a binary `CELSTARS` (`stars.dat`) buffer and render a deterministic human-readable dump.
///
/// # Errors
/// Returns [`ToolError::Loader`] if the binary header or payload is malformed.
pub fn dump_stars_dat(bytes: &[u8]) -> Result<String, ToolError> {
    let mut star_db = StarDatabase::new();
    let mut diagnostics = Vec::new();
    let _ = load_stars_dat(bytes, &mut star_db, &mut diagnostics)?;

    let mut out = String::new();
    let _ = writeln!(
        out,
        "# catalog_number x_ly y_ly z_ly abs_mag spectral_class"
    );
    for star in star_db.iter() {
        let pos = star.position();
        let _ = writeln!(
            out,
            "{} {:.6} {:.6} {:.6} {:.4} {}",
            star.catalog_number(),
            pos.x,
            pos.y,
            pos.z,
            star.abs_mag(),
            star.spectral_class()
        );
    }
    Ok(out)
}

/// Parse text cross-index mappings (`<catalog_number> <celestia_number>` or `<cat>:<cel>`).
///
/// Blank lines and `#`-prefixed comments are ignored.
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] when a non-comment line is malformed.
pub fn parse_cross_index_text(text: &str) -> Result<Vec<CrossIndexEntry>, ToolError> {
    let mut entries = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let pair: Vec<&str> = if line.contains(':') {
            line.split(':').map(str::trim).collect()
        } else {
            line.split_whitespace().collect()
        };
        if pair.len() != 2 {
            return Err(ToolError::InvalidArgument(format!(
                "cross-index line {}: expected '<catalog_number> <celestia_number>'",
                idx + 1
            )));
        }
        let catalog_number = pair[0].parse::<CatalogNumber>().map_err(|_| {
            ToolError::InvalidArgument(format!(
                "cross-index line {}: invalid catalog number '{}'",
                idx + 1,
                pair[0]
            ))
        })?;
        let celestia_number = pair[1].parse::<CatalogNumber>().map_err(|_| {
            ToolError::InvalidArgument(format!(
                "cross-index line {}: invalid celestia number '{}'",
                idx + 1,
                pair[1]
            ))
        })?;
        entries.push(CrossIndexEntry {
            catalog_number,
            celestia_number,
        });
    }
    Ok(entries)
}

/// Encode cross-index records into a binary `CELINDEX` v0x0100 buffer (`xindex`).
///
/// Entries are sorted deterministically by [`CrossIndexEntry::catalog_number`].
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] if the entry count exceeds [`MAX_BINARY_STARS`].
pub fn write_cross_index(entries: &[CrossIndexEntry]) -> Result<Vec<u8>, ToolError> {
    if entries.len() > MAX_BINARY_STARS {
        return Err(ToolError::InvalidArgument(format!(
            "cross-index entry count {} exceeds safety cap {MAX_BINARY_STARS}",
            entries.len()
        )));
    }

    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|e| (e.catalog_number, e.celestia_number));

    let mut writer = BinaryWriter::new();
    writer.write_bytes(CROSSINDEX_MAGIC);
    writer.write_le_u16(CROSSINDEX_VERSION);
    for entry in &sorted {
        writer.write_le_u32(entry.catalog_number);
        writer.write_le_u32(entry.celestia_number);
    }
    Ok(writer.into_inner())
}

/// Decode a binary `CELINDEX` buffer and dump `<catalog_number> <celestia_number>` lines.
///
/// # Errors
/// Returns [`ToolError::Loader`] if the binary header or record alignment is invalid.
pub fn dump_cross_index(bytes: &[u8]) -> Result<String, ToolError> {
    // Validate with the canonical core loader first so format parity is guaranteed.
    let mut name_db = StarNameDatabase::new();
    let count = load_cross_index(bytes, StarCatalog::HenryDraper, &mut name_db)?;

    let mut out = String::with_capacity(count * 16 + 32);
    let _ = writeln!(out, "# catalog_number celestia_number");
    // Payload starts right after 8-byte magic + 2-byte version = 10 bytes.
    let payload = bytes
        .get(10..)
        .ok_or_else(|| ToolError::InvalidArgument(String::from("truncated cross-index payload")))?;
    let (chunks, _) = payload.as_chunks::<8>();
    for chunk in chunks {
        let cat = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let cel = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let _ = writeln!(out, "{cat} {cel}");
    }
    Ok(out)
}
