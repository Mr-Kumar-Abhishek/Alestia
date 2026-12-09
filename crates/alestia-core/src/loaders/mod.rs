//! Catalog loaders for stars (`.dat`/`.stc`), solar systems (`.ssc`), deep-sky objects (`.dsc`),
//! asterisms (`asterisms.dat`), and constellation boundaries (`boundaries.dat`).

pub mod dsc_loader;
pub mod ssc_loader;
pub mod star_loader;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alestia_astro::{DAYS_PER_YEAR, J2000, KM_PER_AU, KeplerElements};
use alestia_ephem::{
    ConstantOrientation, EllipticalOrbit, Orbit, PrecessingRotationModel, RotationModel,
    UniformRotationModel,
};
use alestia_math::{DQuat, deg_to_rad, deg_to_rad_f32};
use alestia_util::{AssociativeArray, BinaryError, ParseError, Value};

use alestia_engine::units::{get_angle, get_julian_date, get_length, get_time};
use alestia_engine::{CategoryObject, UserCategoryManager};

/// Severity of a non-fatal catalog loader diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    /// Non-fatal warning (loading continues).
    Warning,
    /// Recoverable item error (entry skipped, remaining file continues).
    Error,
}

/// Structured diagnostic message emitted during catalog parsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// 1-based line number when known.
    pub line: Option<usize>,
    /// Human-readable message.
    pub message: String,
}

impl Diagnostic {
    /// Create a warning diagnostic.
    #[must_use]
    pub fn warning(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            line,
            message: message.into(),
        }
    }

    /// Create an error diagnostic.
    #[must_use]
    pub fn error(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            line,
            message: message.into(),
        }
    }
}

/// Fatal errors returned by binary or text catalog loaders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoaderError {
    /// Filesystem or asset-source read failure.
    Io(String),
    /// Binary buffer ended unexpectedly.
    Binary(BinaryError),
    /// Catalog syntax error from [`alestia_util::Parser`].
    Parse(ParseError),
    /// Invalid file header, magic bytes, version, or structural invariant.
    InvalidFormat(String),
    /// Declared record count exceeded the safety cap.
    ResourceLimitExceeded {
        /// Human-readable resource description.
        resource: &'static str,
        /// Declared count in the input header.
        count: usize,
        /// Maximum permitted count.
        limit: usize,
    },
}

impl fmt::Display for LoaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "loader I/O error: {msg}"),
            Self::Binary(err) => write!(f, "binary format error: {err}"),
            Self::Parse(err) => write!(f, "catalog syntax error: {err}"),
            Self::InvalidFormat(msg) => write!(f, "invalid catalog format: {msg}"),
            Self::ResourceLimitExceeded {
                resource,
                count,
                limit,
            } => write!(
                f,
                "resource limit exceeded for {resource}: requested {count}, max {limit}"
            ),
        }
    }
}

impl Error for LoaderError {}

impl From<BinaryError> for LoaderError {
    fn from(value: BinaryError) -> Self {
        Self::Binary(value)
    }
}

impl From<ParseError> for LoaderError {
    fn from(value: ParseError) -> Self {
        Self::Parse(value)
    }
}

/// Dependency-injected asset reader enabling deterministic unit tests without disk I/O.
pub trait AssetSource {
    /// Read raw bytes from a relative or absolute asset path.
    ///
    /// # Errors
    /// Returns [`LoaderError::Io`] if the asset does not exist or cannot be read.
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, LoaderError>;

    /// Read a UTF-8 text asset.
    ///
    /// # Errors
    /// Returns [`LoaderError::Io`] if unreadable or [`LoaderError::InvalidFormat`] if invalid UTF-8.
    fn read_string(&self, path: &Path) -> Result<String, LoaderError> {
        let bytes = self.read_bytes(path)?;
        String::from_utf8(bytes)
            .map_err(|err| LoaderError::InvalidFormat(format!("{}: {err}", path.display())))
    }
}

/// Filesystem-backed [`AssetSource`] resolving relative paths against a root directory.
#[derive(Clone, Debug)]
pub struct FsAssetSource {
    root: PathBuf,
}

impl FsAssetSource {
    /// Create a filesystem asset source rooted at `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl AssetSource for FsAssetSource {
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, LoaderError> {
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        };
        std::fs::read(&resolved)
            .map_err(|err| LoaderError::Io(format!("{}: {err}", resolved.display())))
    }
}

/// In-memory [`AssetSource`] backed by a map from normalized forward-slash paths to bytes.
#[derive(Clone, Debug, Default)]
pub struct MemoryAssetSource {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemoryAssetSource {
    /// Create an empty in-memory asset store.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            files: BTreeMap::new(),
        }
    }

    /// Insert a binary or UTF-8 asset under `path`.
    pub fn insert(&mut self, path: impl AsRef<str>, data: impl Into<Vec<u8>>) {
        let key = normalize_asset_key(Path::new(path.as_ref()));
        self.files.insert(key, data.into());
    }
}

impl AssetSource for MemoryAssetSource {
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, LoaderError> {
        let key = normalize_asset_key(path);
        self.files
            .get(&key)
            .cloned()
            .ok_or_else(|| LoaderError::Io(format!("asset not found: {key}")))
    }
}

fn normalize_asset_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Split a Celestia `:`-delimited name string into unique non-empty names.
#[must_use]
pub fn split_colon_names(raw: &str, max_names: usize) -> Vec<String> {
    let mut names = Vec::new();
    for segment in raw.split(':') {
        if !segment.is_empty() && !names.iter().any(|existing| existing == segment) {
            names.push(segment.to_owned());
            if names.len() >= max_names {
                break;
            }
        }
    }
    names
}

/// Apply `"Category"` property (single string or string array) to `object` in `categories`.
pub fn apply_categories_from_hash(
    hash: &AssociativeArray,
    object: &CategoryObject,
    categories: &mut UserCategoryManager,
    domain: &str,
) {
    let Some(val) = hash.get("Category") else {
        return;
    };
    match val {
        Value::String(name) if !name.is_empty() => {
            let cat_id = categories.find_or_add(name, domain);
            if cat_id.is_valid() {
                categories.add_object(object.clone(), cat_id);
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Some(name) = item.as_str()
                    && !name.is_empty()
                {
                    let cat_id = categories.find_or_add(name, domain);
                    if cat_id.is_valid() {
                        categories.add_object(object.clone(), cat_id);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Parse an `EllipticalOrbit { ... }` block into an [`Arc<dyn Orbit>`].
///
/// `use_planet_units`: when `true` (star/planet orbits around a star), defaults are
/// `Period` in Julian years and `SemiMajorAxis` in AU; when `false` (moons around planets),
/// defaults are `Period` in Julian days and `SemiMajorAxis` in km.
#[must_use]
pub fn parse_elliptical_orbit(
    orbit_hash: &AssociativeArray,
    use_planet_units: bool,
) -> Option<Arc<dyn Orbit>> {
    let default_time_scale = if use_planet_units { DAYS_PER_YEAR } else { 1.0 };
    let default_length_scale = if use_planet_units { KM_PER_AU } else { 1.0 };

    let period_days = get_time(orbit_hash, "Period", 1.0, default_time_scale)?;
    let sma_km =
        get_length(orbit_hash, "SemiMajorAxis", 1.0, default_length_scale).or_else(|| {
            let peri = get_length(orbit_hash, "PericenterDistance", 1.0, default_length_scale)?;
            let ecc = orbit_hash.get_number("Eccentricity").unwrap_or(0.0);
            (ecc < 1.0).then_some(peri / (1.0 - ecc))
        })?;
    let eccentricity = orbit_hash.get_number("Eccentricity").unwrap_or(0.0);
    let inclination = deg_to_rad(get_angle(orbit_hash, "Inclination", 1.0, 1.0).unwrap_or(0.0));
    let ascending_node =
        deg_to_rad(get_angle(orbit_hash, "AscendingNode", 1.0, 1.0).unwrap_or(0.0));

    let arg_pericenter = if let Some(arg) = get_angle(orbit_hash, "ArgOfPericenter", 1.0, 1.0) {
        deg_to_rad(arg)
    } else if let Some(long_peri) = get_angle(orbit_hash, "LongOfPericenter", 1.0, 1.0) {
        deg_to_rad(long_peri) - ascending_node
    } else {
        0.0
    };

    let mean_anomaly = if let Some(ma) = get_angle(orbit_hash, "MeanAnomaly", 1.0, 1.0) {
        deg_to_rad(ma)
    } else if let Some(ml) = get_angle(orbit_hash, "MeanLongitude", 1.0, 1.0) {
        deg_to_rad(ml) - (arg_pericenter + ascending_node)
    } else {
        0.0
    };

    let epoch = get_julian_date(orbit_hash, "Epoch").unwrap_or(J2000);
    let elements = KeplerElements {
        semimajor_axis: sma_km,
        eccentricity,
        inclination,
        long_ascending_node: ascending_node,
        arg_pericenter,
        mean_anomaly,
        period: period_days,
    };
    let orbit = EllipticalOrbit::new(&elements, epoch).ok()?;
    Some(Arc::new(orbit))
}

/// Parse a `UniformRotation`, `PrecessingRotation`, or `FixedRotation` block if present.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "rotation model angles and periods match Celestia f32/f64 signatures"
)]
pub fn parse_rotation_model(hash: &AssociativeArray) -> Option<Arc<dyn RotationModel>> {
    if let Some(rot) = hash.get("UniformRotation").and_then(Value::as_hash) {
        let period_days = get_time(rot, "Period", 1.0, 1.0 / 24.0).unwrap_or(1.0);
        let offset =
            deg_to_rad_f32(get_angle(rot, "MeridianAngle", 1.0, 1.0).unwrap_or(0.0) as f32);
        let epoch = get_julian_date(rot, "Epoch").unwrap_or(J2000);
        let inclination =
            deg_to_rad_f32(get_angle(rot, "Inclination", 1.0, 1.0).unwrap_or(0.0) as f32);
        let ascending_node =
            deg_to_rad_f32(get_angle(rot, "AscendingNode", 1.0, 1.0).unwrap_or(0.0) as f32);
        return Some(Arc::new(UniformRotationModel::new(
            period_days,
            offset,
            epoch,
            inclination,
            ascending_node,
        )));
    }

    if let Some(rot) = hash.get("PrecessingRotation").and_then(Value::as_hash) {
        let period_days = get_time(rot, "Period", 1.0, 1.0 / 24.0).unwrap_or(1.0);
        let offset =
            deg_to_rad_f32(get_angle(rot, "MeridianAngle", 1.0, 1.0).unwrap_or(0.0) as f32);
        let epoch = get_julian_date(rot, "Epoch").unwrap_or(J2000);
        let inclination =
            deg_to_rad_f32(get_angle(rot, "Inclination", 1.0, 1.0).unwrap_or(0.0) as f32);
        let ascending_node =
            deg_to_rad_f32(get_angle(rot, "AscendingNode", 1.0, 1.0).unwrap_or(0.0) as f32);
        let prec_period_days = get_time(rot, "PrecessionPeriod", 1.0, DAYS_PER_YEAR).unwrap_or(0.0);
        return Some(Arc::new(PrecessingRotationModel::new(
            period_days,
            offset,
            epoch,
            inclination,
            ascending_node,
            prec_period_days,
        )));
    }

    if let Some(rot) = hash.get("FixedRotation").and_then(Value::as_hash) {
        let meridian = deg_to_rad(get_angle(rot, "MeridianAngle", 1.0, 1.0).unwrap_or(0.0));
        let inclination = deg_to_rad(get_angle(rot, "Inclination", 1.0, 1.0).unwrap_or(0.0));
        let ascending_node = deg_to_rad(get_angle(rot, "AscendingNode", 1.0, 1.0).unwrap_or(0.0));
        let q = DQuat::from_rotation_y(-ascending_node)
            * DQuat::from_rotation_x(-inclination)
            * DQuat::from_rotation_y(meridian);
        return Some(Arc::new(ConstantOrientation::new(q)));
    }

    None
}
