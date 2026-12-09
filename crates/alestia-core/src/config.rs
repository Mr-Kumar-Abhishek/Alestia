//! `celestia.cfg` configuration parser and typed settings (`FR-016`).
//!
//! Matches Celestia v1.7.0 `src/celestia/configfile.cpp` and `test/unit/loader_validation_test.cpp`,
//! including layered config merging, `ToneMappingMode`, `SRGBRendering`, and independent
//! scene/presentation MSAA overrides.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use alestia_engine::SpectralClass;
use alestia_util::{AssociativeArray, LayoutDirection, ParseError, Parser, TokenType, Value};

/// Errors produced while loading or parsing a `celestia.cfg` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Failed to read configuration file from disk.
    Io(String),
    /// Expected the top-level `Configuration` identifier before `{ ... }`.
    ExpectedConfigurationHeader {
        /// 1-based line number where the unexpected token occurred.
        line: usize,
    },
    /// Top-level `Configuration` value was not a `{ ... }` property block.
    InvalidRootBlock {
        /// 1-based line number of the malformed root block.
        line: usize,
    },
    /// Underlying syntax error from [`Parser`].
    Parse(ParseError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "config I/O error: {msg}"),
            Self::ExpectedConfigurationHeader { line } => {
                write!(f, "line {line}: expected 'Configuration' header")
            }
            Self::InvalidRootBlock { line } => {
                write!(
                    f,
                    "line {line}: 'Configuration' must be followed by a '{{ ... }}' block"
                )
            }
            Self::Parse(err) => write!(f, "config parse error: {err}"),
        }
    }
}

impl Error for ConfigError {}

impl From<ParseError> for ConfigError {
    fn from(value: ParseError) -> Self {
        Self::Parse(value)
    }
}

/// HDR tone-mapping operator applied during the sRGB post-process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToneMappingMode {
    /// No tone mapping (`"Off"` — HDR highlights hard-clip).
    #[default]
    None,
    /// Exponential tone mapping (`"Manual"` / `"Exponential"`).
    Manual,
    /// ACES filmic curve (`"ACES"`).
    Aces,
    /// Reinhard operator (`"Reinhard"`).
    Reinhard,
}

impl ToneMappingMode {
    /// Parse a case-insensitive tone-mapping mode name matching Celestia's `applyToneMappingMode`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("Off") {
            Some(Self::None)
        } else if value.eq_ignore_ascii_case("Manual") || value.eq_ignore_ascii_case("Exponential")
        {
            Some(Self::Manual)
        } else if value.eq_ignore_ascii_case("ACES") {
            Some(Self::Aces)
        } else if value.eq_ignore_ascii_case("Reinhard") {
            Some(Self::Reinhard)
        } else {
            None
        }
    }
}

/// Scene projection mode (`ProjectionMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProjectionMode {
    /// Standard rectilinear perspective projection (`"perspective"`).
    #[default]
    Perspective,
    /// Dome fisheye projection (`"fisheye"`).
    Fisheye,
}

impl ProjectionMode {
    /// Parse a case-insensitive projection mode string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("perspective") {
            Some(Self::Perspective)
        } else if value.eq_ignore_ascii_case("fisheye") {
            Some(Self::Fisheye)
        } else {
            None
        }
    }
}

/// Viewport distortion post-process (`ViewportEffect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewportEffect {
    /// No viewport distortion (`"none"`).
    #[default]
    None,
    /// Paul Bourke `.map` mesh warp distortion (`"warpmesh"`).
    WarpMesh,
}

impl ViewportEffect {
    /// Parse a case-insensitive viewport effect string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("none") {
            Some(Self::None)
        } else if value.eq_ignore_ascii_case("warpmesh") {
            Some(Self::WarpMesh)
        } else {
            None
        }
    }
}

/// HUD measurement system (`MeasurementSystem`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeasurementSystem {
    /// Metric / SI units (`"metric"`).
    #[default]
    Metric,
    /// Imperial units (`"imperial"`).
    Imperial,
}

impl MeasurementSystem {
    /// Parse a case-insensitive measurement system name.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("metric") {
            Some(Self::Metric)
        } else if value.eq_ignore_ascii_case("imperial") {
            Some(Self::Imperial)
        } else {
            None
        }
    }
}

/// HUD temperature scale (`TemperatureScale`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TemperatureScale {
    /// Kelvin (`"kelvin"`).
    #[default]
    Kelvin,
    /// Degrees Celsius (`"celsius"`).
    Celsius,
    /// Degrees Fahrenheit (`"fahrenheit"`).
    Fahrenheit,
}

impl TemperatureScale {
    /// Parse a case-insensitive temperature scale name.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("kelvin") {
            Some(Self::Kelvin)
        } else if value.eq_ignore_ascii_case("celsius") {
            Some(Self::Celsius)
        } else if value.eq_ignore_ascii_case("fahrenheit") {
            Some(Self::Fahrenheit)
        } else {
            None
        }
    }
}

/// Sandbox policy for `.celx` Lua system access requests (`ScriptSystemAccessPolicy`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScriptSystemAccessPolicy {
    /// Prompt the user (`"ask"`).
    #[default]
    Ask,
    /// Always allow (`"allow"`).
    Allow,
    /// Always deny (`"deny"`).
    Deny,
}

impl ScriptSystemAccessPolicy {
    /// Parse a case-insensitive policy name.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("ask") {
            Some(Self::Ask)
        } else if value.eq_ignore_ascii_case("allow") {
            Some(Self::Allow)
        } else if value.eq_ignore_ascii_case("deny") {
            Some(Self::Deny)
        } else {
            None
        }
    }
}

/// Data file and directory paths configured in `celestia.cfg`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigPaths {
    /// Binary star database (`StarDatabase`).
    pub star_database_file: Option<PathBuf>,
    /// Star names text database (`StarNameDatabase`).
    pub star_names_file: Option<PathBuf>,
    /// Solar system `.ssc` catalog list (`SolarSystemCatalogs`).
    pub solar_system_files: Vec<PathBuf>,
    /// Star `.stc` catalog list (`StarCatalogs`).
    pub star_catalog_files: Vec<PathBuf>,
    /// Deep sky `.dsc` catalog list (`DeepSkyCatalogs`).
    pub dso_catalog_files: Vec<PathBuf>,
    /// Add-on directories (`ExtrasDirectories`).
    pub extras_dirs: Vec<PathBuf>,
    /// Relative catalog paths to skip (`SkipExtras`).
    pub skip_extras: Vec<PathBuf>,
    /// Constellation asterisms file (`AsterismsFile`).
    pub asterisms_file: Option<PathBuf>,
    /// Constellation boundaries file (`BoundariesFile`).
    pub boundaries_file: Option<PathBuf>,
    /// Bookmarks file (`FavoritesFile`).
    pub favorites_file: Option<PathBuf>,
    /// Startup script (`InitScript`).
    pub init_script_file: Option<PathBuf>,
    /// Demo script (`DemoScript`).
    pub demo_script_file: Option<PathBuf>,
    /// Tour guide destinations file (`DestinationFile`).
    pub destinations_file: Option<PathBuf>,
    /// Henry Draper cross-index file (`HDCrossIndex`).
    pub hd_cross_index_file: Option<PathBuf>,
    /// SAO cross-index file (`SAOCrossIndex`).
    pub sao_cross_index_file: Option<PathBuf>,
    /// Paul Bourke warp mesh `.map` file (`WarpMeshFile`).
    pub warp_mesh_file: Option<PathBuf>,
    /// Optional NIST `leap-seconds.list` override (`LeapSecondsFile`).
    pub leap_seconds_file: Option<PathBuf>,
    /// Screenshot directory for `.celx` scripts (`ScriptScreenshotDirectory`).
    pub script_screenshot_directory: Option<PathBuf>,
    /// Optional Lua hook script (`LuaHook`).
    pub lua_hook: Option<PathBuf>,
    /// Splash/logo graphic file (`LogoTexture`).
    pub logo_texture: Option<PathBuf>,
}

/// UI font descriptors (`Font`, `LabelFont`, `TitleFont`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontConfig {
    /// Main informational HUD font.
    pub main_font: String,
    /// Object and location label font.
    pub label_font: String,
    /// Large title/message font.
    pub title_font: String,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            main_font: String::from("DejaVuSans.ttf,9"),
            label_font: String::from("DejaVuSans.ttf,9"),
            title_font: String::from("DejaVuSans-Bold.ttf,15"),
        }
    }
}

/// Mouse and pointer navigation settings.
#[derive(Clone, Debug, PartialEq)]
pub struct MouseConfig {
    /// Cursor theme (`"crosshair"`, `"inverting crosshair"`, `"arrow"`).
    pub cursor: String,
    /// Keyboard rotation acceleration (`RotateAcceleration`).
    pub rotate_acceleration: f32,
    /// Mouse rotation sensitivity (`MouseRotationSensitivity`).
    pub rotation_sensitivity: f32,
    /// Invert scroll wheel zoom (`ReverseMouseWheel`).
    pub reverse_wheel: bool,
    /// Ray-based surface dragging (`RayBasedDragging`).
    pub ray_based_dragging: bool,
    /// Keep focus point fixed when zooming (`FocusZooming`).
    pub focus_zooming: bool,
}

impl Default for MouseConfig {
    fn default() -> Self {
        Self {
            cursor: String::from("crosshair"),
            rotate_acceleration: 120.0,
            rotation_sensitivity: 1.0,
            reverse_wheel: false,
            ray_based_dragging: false,
            focus_zooming: false,
        }
    }
}

/// Camera / observer behavior settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObserverConfig {
    /// Align camera parallel to surface when landing (`AlignCameraToSurfaceOnLand`).
    pub align_camera_to_surface_on_land: bool,
}

/// Atmospheric integration settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtmosphereRenderConfig {
    /// Integration segments (`1..=16`, default `3`).
    pub segment_count: u32,
    /// Cloud integration segments (`1..=16`, default `2`).
    pub cloud_segment_count: u32,
    /// Outer edge relative density threshold (`(0, 1)`, default `0.000125`).
    pub extinction_threshold: f32,
    /// Use Rayleigh and Mie scale heights independently (`SeparateRayleighMieScaleHeights`).
    pub separate_rayleigh_mie_scale_heights: bool,
}

impl Default for AtmosphereRenderConfig {
    fn default() -> Self {
        Self {
            segment_count: 3,
            cloud_segment_count: 2,
            extinction_threshold: 0.000_125,
            separate_rayleigh_mie_scale_heights: false,
        }
    }
}

/// Shadow, eclipse, and texture filtering settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureRenderConfig {
    /// Ring/body shadow texture size (`ShadowTextureSize`, default `256`).
    pub shadow_size: u32,
    /// Eclipse shadow texture size (`EclipseTextureSize`, default `128`).
    pub eclipse_size: u32,
    /// Anisotropic filtering samples (`TextureAnisotropy >= 1`, default `8`).
    pub anisotropy: u32,
}

impl Default for TextureRenderConfig {
    fn default() -> Self {
        Self {
            shadow_size: 256,
            eclipse_size: 128,
            anisotropy: 8,
        }
    }
}

/// Irradiance PSF star rendering parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarRenderConfig {
    /// Point-mode pixel cone radius (`1.0..=10.0`, default `1.5`).
    pub point_radius: f32,
    /// Spencer eye-PSF glow optimization (`0.05..=1.0`, default `0.1`).
    pub optimization: f32,
    /// Per-star irradiance soft-clip ceiling (`0.0` disables, else `1.0..=1e6`, default `500.0`).
    pub max_irradiance: f32,
    /// Dim-star soft-clip threshold factor (`1.0..=100.0`, default `10.0`).
    pub dim_clip_factor: f32,
    /// Per-star irradiance exposure multiplier (`1e-3..=1e6`, default `20.0`).
    pub exposure: f32,
}

impl Default for StarRenderConfig {
    fn default() -> Self {
        Self {
            point_radius: 1.5,
            optimization: 0.1,
            max_irradiance: 500.0,
            dim_clip_factor: 10.0,
            exposure: 20.0,
        }
    }
}

/// Linear HDR, sRGB, tone-mapping, and MSAA output target configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputRenderConfig {
    /// Enable linear-light HDR + sRGB post-process (`SRGBRendering`).
    pub srgb: bool,
    /// Selected tone-mapping curve (`ToneMappingMode`).
    pub tone_mapping: ToneMappingMode,
    /// Exponential tone-mapping exposure (`1e-3..=1e6`, default `1.0`).
    pub tone_mapping_exposure: f32,
    /// Explicit scene MSAA override (`SceneAntialiasingSamples`).
    pub scene_aa_samples: Option<u32>,
    /// Presentation/window MSAA samples (`PresentAntialiasingSamples`, default `1`).
    pub present_aa_samples: u32,
}

impl Default for OutputRenderConfig {
    fn default() -> Self {
        Self {
            srgb: false,
            tone_mapping: ToneMappingMode::None,
            tone_mapping_exposure: 1.0,
            scene_aa_samples: None,
            present_aa_samples: 1,
        }
    }
}

/// Aggregated rendering detail settings from `celestia.cfg`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderDetails {
    /// End of orbit path window in periods (`OrbitWindowEnd`, default `0.5`).
    pub orbit_window_end: f32,
    /// Number of orbital periods rendered (`OrbitPeriodsShown`, default `1.0`).
    pub orbit_periods_shown: f32,
    /// Fraction of orbit window faded linearly (`LinearFadeFraction`, default `0.0`).
    pub linear_fade_fraction: f32,
    /// Default faintest visible magnitude (`FaintestVisibleMagnitude`, default `6.0`).
    pub faintest_visible: f32,
    /// Asterism fade start distance in light-years (`RenderAsterismsFadeStartDist`).
    pub render_asterisms_fade_start_dist: f32,
    /// Asterism fade end distance in light-years (`RenderAsterismsFadeEndDist`).
    pub render_asterisms_fade_end_dist: f32,
    /// Boundary fade start distance in light-years (`RenderBoundariesFadeStartDist`).
    pub render_boundaries_fade_start_dist: f32,
    /// Boundary fade end distance in light-years (`RenderBoundariesFadeEndDist`).
    pub render_boundaries_fade_end_dist: f32,
    /// Constellation label fade start distance in light-years (`LabelConstellationsFadeStartDist`).
    pub label_constellations_fade_start_dist: f32,
    /// Constellation label fade end distance in light-years (`LabelConstellationsFadeEndDist`).
    pub label_constellations_fade_end_dist: f32,
    /// Number of orbit sample points (`OrbitPathSamplePoints`, default `100`).
    pub orbit_path_sample_points: u32,
    /// Legacy fallback scene MSAA samples (`AntialiasingSamples`, default `1`).
    pub aa_samples: u32,
    /// Maximum solar-system render distance in light-years (`1.0..=10.0`, default `1.0`).
    pub solar_system_max_distance: f32,
    /// Shadow map texture resolution (`ShadowMapSize`, default `0`).
    pub shadow_map_size: u32,
    /// Disabled OpenGL extensions (`IgnoreGLExtensions`).
    pub ignore_gl_extensions: Vec<String>,
    /// Texture and shadow map settings.
    pub textures: TextureRenderConfig,
    /// Atmospheric scattering settings.
    pub atmosphere: AtmosphereRenderConfig,
    /// Irradiance PSF star rendering settings.
    pub stars: StarRenderConfig,
    /// Output HDR/sRGB/MSAA settings.
    pub output: OutputRenderConfig,
}

impl Default for RenderDetails {
    fn default() -> Self {
        Self {
            orbit_window_end: 0.5,
            orbit_periods_shown: 1.0,
            linear_fade_fraction: 0.0,
            faintest_visible: 6.0,
            render_asterisms_fade_start_dist: 600.0,
            render_asterisms_fade_end_dist: 65_200.0,
            render_boundaries_fade_start_dist: 6.0,
            render_boundaries_fade_end_dist: 20.0,
            label_constellations_fade_start_dist: 600.0,
            label_constellations_fade_end_dist: 65_200.0,
            orbit_path_sample_points: 100,
            aa_samples: 1,
            solar_system_max_distance: 1.0,
            shadow_map_size: 0,
            ignore_gl_extensions: Vec::new(),
            textures: TextureRenderConfig::default(),
            atmosphere: AtmosphereRenderConfig::default(),
            stars: StarRenderConfig::default(),
            output: OutputRenderConfig::default(),
        }
    }
}

impl RenderDetails {
    /// Effective scene MSAA sample count, honoring `SceneAntialiasingSamples` over legacy
    /// `AntialiasingSamples` (matching Celestia's `getSceneAASamples`).
    #[must_use]
    pub const fn scene_aa_samples(&self) -> u32 {
        match self.output.scene_aa_samples {
            Some(explicit) => explicit,
            None => self.aa_samples,
        }
    }
}

/// Default star texture paths mapped by spectral class (`StarTextures { ... }`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StarTextureConfig {
    /// Fallback texture (`Default`).
    pub default: Option<String>,
    /// Neutron star texture (`NeutronStar`).
    pub neutron_star: Option<String>,
    /// Per-spectral-class texture paths (`O`, `B`, `A`, ..., `WD`).
    pub by_spectral_class: BTreeMap<SpectralClass, String>,
}

/// Full parsed `celestia.cfg` configuration (`FR-016`).
#[derive(Clone, Debug, PartialEq)]
pub struct CelestiaConfig {
    /// Catalog, script, and data paths.
    pub paths: ConfigPaths,
    /// HUD and label fonts.
    pub fonts: FontConfig,
    /// Mouse/pointer preferences.
    pub mouse: MouseConfig,
    /// Observer/camera preferences.
    pub observer: ObserverConfig,
    /// Rendering and post-process parameters.
    pub render_details: RenderDetails,
    /// Default star textures by spectral class.
    pub star_textures: StarTextureConfig,
    /// Projection mode (`Perspective` / `Fisheye`).
    pub projection_mode: ProjectionMode,
    /// Viewport distortion effect (`None` / `WarpMesh`).
    pub viewport_effect: ViewportEffect,
    /// `FFmpeg` `x264` encoder options (`X264EncoderOptions`).
    pub x264_encoder_options: String,
    /// `FFmpeg` `FFVHUFF` encoder options (`FFVHEncoderOptions`).
    pub ffvh_encoder_options: String,
    /// HUD unit system (`Metric` / `Imperial`).
    pub measurement_system: MeasurementSystem,
    /// HUD temperature scale (`Kelvin` / `Celsius` / `Fahrenheit`).
    pub temperature_scale: TemperatureScale,
    /// Text layout direction (`Ltr` / `Rtl`).
    pub layout_direction: LayoutDirection,
    /// `.celx` Lua system access policy (`Ask` / `Allow` / `Deny`).
    pub script_system_access_policy: ScriptSystemAccessPolicy,
    /// Number of rows retained in the on-screen debug log (`LogSize`, default `200`).
    pub console_log_rows: u32,
    /// Raw parsed `Configuration` property map (for `.celx` / extension queries).
    pub raw_params: AssociativeArray,
}

impl Default for CelestiaConfig {
    fn default() -> Self {
        Self {
            paths: ConfigPaths::default(),
            fonts: FontConfig::default(),
            mouse: MouseConfig::default(),
            observer: ObserverConfig::default(),
            render_details: RenderDetails::default(),
            star_textures: StarTextureConfig::default(),
            projection_mode: ProjectionMode::default(),
            viewport_effect: ViewportEffect::default(),
            x264_encoder_options: String::new(),
            ffvh_encoder_options: String::new(),
            measurement_system: MeasurementSystem::default(),
            temperature_scale: TemperatureScale::default(),
            layout_direction: LayoutDirection::Ltr,
            script_system_access_policy: ScriptSystemAccessPolicy::default(),
            console_log_rows: 200,
            raw_params: AssociativeArray::new(),
        }
    }
}

/// Parse a `celestia.cfg` document from UTF-8 text and layer its values onto `config`.
///
/// Calling this multiple times layers overrides onto an existing [`CelestiaConfig`],
/// preserving explicit per-target settings (such as `SceneAntialiasingSamples`) just like
/// Celestia's `ReadCelestiaConfig`.
///
/// # Errors
/// Returns [`ConfigError`] if the `Configuration { ... }` header or syntax is malformed.
pub fn read_celestia_config_str(
    input: &str,
    config: &mut CelestiaConfig,
) -> Result<(), ConfigError> {
    let mut parser = Parser::from_str(input);
    let tok = parser.tokenizer_mut().next_token();
    if tok != TokenType::Name || parser.tokenizer().name_value() != Some("Configuration") {
        return Err(ConfigError::ExpectedConfigurationHeader {
            line: parser.tokenizer().line_number(),
        });
    }

    let root_line = parser.tokenizer().line_number();
    let root_val = parser.read_value()?;
    let Value::Hash(params) = root_val else {
        return Err(ConfigError::InvalidRootBlock { line: root_line });
    };

    apply_paths(&mut config.paths, &params);
    apply_fonts(&mut config.fonts, &params);
    apply_mouse(&mut config.mouse, &params);
    apply_observer(&mut config.observer, &params);
    apply_render_details(&mut config.render_details, &params);
    apply_star_textures(&mut config.star_textures, &params);
    apply_general_settings(config, &params);
    config.raw_params = params;
    Ok(())
}

/// Read and parse a `celestia.cfg` file from disk, layering its values onto `config`.
///
/// # Errors
/// Returns [`ConfigError::Io`] if the file cannot be read, or a parse error if malformed.
pub fn read_celestia_config_file(
    path: &Path,
    config: &mut CelestiaConfig,
) -> Result<(), ConfigError> {
    let contents = std::fs::read_to_string(path)
        .map_err(|err| ConfigError::Io(format!("{}: {err}", path.display())))?;
    read_celestia_config_str(&contents, config)
}

fn apply_path(target: &mut Option<PathBuf>, hash: &AssociativeArray, key: &str) {
    if let Some(s) = hash.get_string(key) {
        *target = Some(PathBuf::from(s));
    }
}

fn apply_path_array(target: &mut Vec<PathBuf>, hash: &AssociativeArray, key: &str) {
    let Some(val) = hash.get(key) else {
        return;
    };
    match val {
        Value::Array(items) => {
            for item in items {
                let Some(s) = item.as_str() else {
                    break;
                };
                target.push(PathBuf::from(s));
            }
        }
        Value::String(s) => target.push(PathBuf::from(s)),
        _ => {}
    }
}

fn apply_string_array(target: &mut Vec<String>, hash: &AssociativeArray, key: &str) {
    let Some(items) = hash.get(key).and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let Some(s) = item.as_str() else {
            break;
        };
        target.push(s.to_owned());
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "celestia.cfg numeric properties fit in f32 matching upstream configfile.cpp"
)]
fn get_f32(hash: &AssociativeArray, key: &str) -> Option<f32> {
    let v = hash.get_number(key)?;
    v.is_finite().then_some(v as f32)
}

fn get_u32(hash: &AssociativeArray, key: &str) -> Option<u32> {
    let v = hash.get_i64(key)?;
    u32::try_from(v).ok()
}

fn apply_paths(paths: &mut ConfigPaths, hash: &AssociativeArray) {
    apply_path(&mut paths.star_database_file, hash, "StarDatabase");
    apply_path(&mut paths.star_names_file, hash, "StarNameDatabase");
    apply_path_array(&mut paths.solar_system_files, hash, "SolarSystemCatalogs");
    apply_path_array(&mut paths.star_catalog_files, hash, "StarCatalogs");
    apply_path_array(&mut paths.dso_catalog_files, hash, "DeepSkyCatalogs");
    apply_path_array(&mut paths.extras_dirs, hash, "ExtrasDirectories");
    apply_path_array(&mut paths.skip_extras, hash, "SkipExtras");
    apply_path(&mut paths.asterisms_file, hash, "AsterismsFile");
    apply_path(&mut paths.boundaries_file, hash, "BoundariesFile");
    apply_path(&mut paths.favorites_file, hash, "FavoritesFile");
    apply_path(&mut paths.init_script_file, hash, "InitScript");
    apply_path(&mut paths.demo_script_file, hash, "DemoScript");
    apply_path(&mut paths.destinations_file, hash, "DestinationFile");
    apply_path(&mut paths.hd_cross_index_file, hash, "HDCrossIndex");
    apply_path(&mut paths.sao_cross_index_file, hash, "SAOCrossIndex");
    apply_path(&mut paths.warp_mesh_file, hash, "WarpMeshFile");
    apply_path(&mut paths.leap_seconds_file, hash, "LeapSecondsFile");
    apply_path(
        &mut paths.script_screenshot_directory,
        hash,
        "ScriptScreenshotDirectory",
    );
    apply_path(&mut paths.lua_hook, hash, "LuaHook");
    apply_path(&mut paths.logo_texture, hash, "LogoTexture");
}

fn apply_fonts(fonts: &mut FontConfig, hash: &AssociativeArray) {
    if let Some(s) = hash.get_string("Font") {
        s.clone_into(&mut fonts.main_font);
    }
    if let Some(s) = hash.get_string("LabelFont") {
        s.clone_into(&mut fonts.label_font);
    }
    if let Some(s) = hash.get_string("TitleFont") {
        s.clone_into(&mut fonts.title_font);
    }
}

fn apply_mouse(mouse: &mut MouseConfig, hash: &AssociativeArray) {
    if let Some(s) = hash.get_string("Cursor") {
        s.clone_into(&mut mouse.cursor);
    }
    if let Some(v) = get_f32(hash, "RotateAcceleration") {
        mouse.rotate_acceleration = v;
    }
    if let Some(v) = get_f32(hash, "MouseRotationSensitivity") {
        mouse.rotation_sensitivity = v;
    }
    if let Some(b) = hash.get_bool("ReverseMouseWheel") {
        mouse.reverse_wheel = b;
    }
    if let Some(b) = hash.get_bool("RayBasedDragging") {
        mouse.ray_based_dragging = b;
    }
    if let Some(b) = hash.get_bool("FocusZooming") {
        mouse.focus_zooming = b;
    }
}

fn apply_observer(observer: &mut ObserverConfig, hash: &AssociativeArray) {
    if let Some(b) = hash.get_bool("AlignCameraToSurfaceOnLand") {
        observer.align_camera_to_surface_on_land = b;
    }
}

fn apply_render_details(rd: &mut RenderDetails, hash: &AssociativeArray) {
    if let Some(v) = get_f32(hash, "OrbitWindowEnd") {
        rd.orbit_window_end = v;
    }
    if let Some(v) = get_f32(hash, "OrbitPeriodsShown") {
        rd.orbit_periods_shown = v;
    }
    if let Some(v) = get_f32(hash, "LinearFadeFraction") {
        rd.linear_fade_fraction = v;
    }
    if let Some(v) = get_f32(hash, "FaintestVisibleMagnitude") {
        rd.faintest_visible = v;
    }
    apply_fade_distances(rd, hash);
    apply_atmosphere_and_texture_render(rd, hash);
    apply_output_and_star_render(rd, hash);
}

fn apply_fade_distances(rd: &mut RenderDetails, hash: &AssociativeArray) {
    if let Some(v) = get_f32(hash, "RenderAsterismsFadeStartDist") {
        rd.render_asterisms_fade_start_dist = v;
    }
    if let Some(v) = get_f32(hash, "RenderAsterismsFadeEndDist") {
        rd.render_asterisms_fade_end_dist = v;
    }
    if let Some(v) = get_f32(hash, "RenderBoundariesFadeStartDist") {
        rd.render_boundaries_fade_start_dist = v;
    }
    if let Some(v) = get_f32(hash, "RenderBoundariesFadeEndDist") {
        rd.render_boundaries_fade_end_dist = v;
    }
    if let Some(v) = get_f32(hash, "LabelConstellationsFadeStartDist") {
        rd.label_constellations_fade_start_dist = v;
    }
    if let Some(v) = get_f32(hash, "LabelConstellationsFadeEndDist") {
        rd.label_constellations_fade_end_dist = v;
    }
}

fn apply_atmosphere_and_texture_render(rd: &mut RenderDetails, hash: &AssociativeArray) {
    if let Some(v) = get_u32(hash, "ShadowTextureSize") {
        rd.textures.shadow_size = v;
    }
    if let Some(v) = get_u32(hash, "EclipseTextureSize") {
        rd.textures.eclipse_size = v;
    }
    if let Some(v) = get_u32(hash, "TextureAnisotropy") {
        rd.textures.anisotropy = v.max(1);
    }
    if let Some(v) = get_u32(hash, "OrbitPathSamplePoints") {
        rd.orbit_path_sample_points = v;
    }
    if let Some(v) = get_u32(hash, "AtmosphereSegmentCount") {
        rd.atmosphere.segment_count = v.clamp(1, 16);
    }
    if let Some(v) = get_u32(hash, "CloudSegmentCount") {
        rd.atmosphere.cloud_segment_count = v.clamp(1, 16);
    }
    if let Some(v) = get_f32(hash, "AtmosphereExtinctionThreshold") {
        rd.atmosphere.extinction_threshold = if v > 0.0 && v < 1.0 { v } else { 0.000_125 };
    }
    if let Some(b) = hash.get_bool("SeparateRayleighMieScaleHeights") {
        rd.atmosphere.separate_rayleigh_mie_scale_heights = b;
    }
    if let Some(v) = get_u32(hash, "AntialiasingSamples") {
        rd.aa_samples = v;
    }
    if let Some(v) = get_u32(hash, "SceneAntialiasingSamples") {
        rd.output.scene_aa_samples = Some(v);
    }
    if let Some(v) = get_u32(hash, "PresentAntialiasingSamples") {
        rd.output.present_aa_samples = v;
    }
    if let Some(v) = get_f32(hash, "SolarSystemMaxDistance") {
        rd.solar_system_max_distance = v.clamp(1.0, 10.0);
    }
    if let Some(v) = get_u32(hash, "ShadowMapSize") {
        rd.shadow_map_size = v;
    }
    apply_string_array(&mut rd.ignore_gl_extensions, hash, "IgnoreGLExtensions");
}

fn apply_output_and_star_render(rd: &mut RenderDetails, hash: &AssociativeArray) {
    if let Some(b) = hash.get_bool("SRGBRendering") {
        rd.output.srgb = b;
    }
    if let Some(v) = get_f32(hash, "ToneMappingExposure") {
        rd.output.tone_mapping_exposure = v.clamp(1.0e-3, 1.0e6);
    }
    if let Some(mode_str) = hash.get_string("ToneMappingMode")
        && let Some(mode) = ToneMappingMode::parse(mode_str)
    {
        rd.output.tone_mapping = mode;
    }
    if let Some(v) = get_f32(hash, "StarPointRadius") {
        rd.stars.point_radius = v.clamp(1.0, 10.0);
    }
    if let Some(v) = get_f32(hash, "StarOptimization") {
        rd.stars.optimization = v.clamp(0.05, 1.0);
    }
    if let Some(v) = get_f32(hash, "StarMaxIrradiance") {
        rd.stars.max_irradiance = if v <= 0.0 { 0.0 } else { v.clamp(1.0, 1.0e6) };
    }
    if let Some(v) = get_f32(hash, "StarDimClipFactor") {
        rd.stars.dim_clip_factor = v.clamp(1.0, 100.0);
    }
    if let Some(v) = get_f32(hash, "StarExposure") {
        rd.stars.exposure = v.clamp(1.0e-3, 1.0e6);
    }
}

fn apply_star_textures(star_textures: &mut StarTextureConfig, hash: &AssociativeArray) {
    let Some(table) = hash.get("StarTextures").and_then(Value::as_hash) else {
        return;
    };

    if let Some(s) = table.get_string("Default") {
        star_textures.default = Some(s.to_owned());
    }
    if let Some(s) = table.get_string("NeutronStar") {
        star_textures.neutron_star = Some(s.to_owned());
    }

    let mappings = [
        ("O", SpectralClass::O),
        ("B", SpectralClass::B),
        ("A", SpectralClass::A),
        ("F", SpectralClass::F),
        ("G", SpectralClass::G),
        ("K", SpectralClass::K),
        ("M", SpectralClass::M),
        ("R", SpectralClass::R),
        ("S", SpectralClass::S),
        ("N", SpectralClass::N),
        ("WC", SpectralClass::Wc),
        ("WN", SpectralClass::Wn),
        ("WO", SpectralClass::Wo),
        ("Unknown", SpectralClass::Unknown),
        ("L", SpectralClass::L),
        ("T", SpectralClass::T),
        ("Y", SpectralClass::Y),
        ("C", SpectralClass::C),
        ("WD", SpectralClass::D),
    ];

    for (key, spectral_class) in mappings {
        if let Some(s) = table.get_string(key) {
            star_textures
                .by_spectral_class
                .insert(spectral_class, s.to_owned());
        }
    }
}

fn apply_general_settings(config: &mut CelestiaConfig, hash: &AssociativeArray) {
    if let Some(s) = hash.get_string("ProjectionMode")
        && let Some(mode) = ProjectionMode::parse(s)
    {
        config.projection_mode = mode;
    }
    if let Some(s) = hash.get_string("ViewportEffect")
        && let Some(effect) = ViewportEffect::parse(s)
    {
        config.viewport_effect = effect;
    }
    if let Some(s) = hash.get_string("X264EncoderOptions") {
        s.clone_into(&mut config.x264_encoder_options);
    }
    if let Some(s) = hash.get_string("FFVHEncoderOptions") {
        s.clone_into(&mut config.ffvh_encoder_options);
    }
    if let Some(s) = hash.get_string("MeasurementSystem")
        && let Some(system) = MeasurementSystem::parse(s)
    {
        config.measurement_system = system;
    }
    if let Some(s) = hash.get_string("TemperatureScale")
        && let Some(scale) = TemperatureScale::parse(s)
    {
        config.temperature_scale = scale;
    }
    if let Some(s) = hash.get_string("LayoutDirection")
        && let Some(dir) = LayoutDirection::parse(s)
    {
        config.layout_direction = dir;
    }
    if let Some(s) = hash.get_string("ScriptSystemAccessPolicy")
        && let Some(policy) = ScriptSystemAccessPolicy::parse(s)
    {
        config.script_system_access_policy = policy;
    }
    if let Some(rows) = get_u32(hash, "LogSize") {
        config.console_log_rows = rows;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upstream_celestia_cfg_directives() -> Result<(), String> {
        let src = r#"
        Configuration
        {
          StarDatabase                 "data/stars.dat"
          StarNameDatabase             "data/starnames.dat"
          StarCatalogs               [ "data/stars-named.stc" "data/stars-near.stc" ]
          HDCrossIndex                 "data/starxindex-hd.dat"
          SAOCrossIndex                "data/starxindex-sao.dat"
          SolarSystemCatalogs        [ "data/solarsys.ssc" "data/earth_locs.ssc" ]
          DeepSkyCatalogs            [ "data/galaxies.dsc" "data/globulars.dsc" ]
          AsterismsFile                "data/asterisms.dat"
          BoundariesFile               "data/boundaries.dat"
          StarTextures {
            Default "astar.*"
            G "gstar.*"
            WD "whitedwarf.*"
            NeutronStar "ostar.*"
          }
          FavoritesFile                "favorites.cel"
          DestinationFile              "guide.cel"
          Cursor                       "crosshair"
          ExtrasDirectories          [ "extras-standard" "extras" ]
          ProjectionMode               "fisheye"
          ViewportEffect               "warpmesh"
          WarpMeshFile                 "warp.map"
          LeapSecondsFile              "/usr/share/zoneinfo/leap-seconds.list"
          LayoutDirection              "rtl"
          MeasurementSystem            "imperial"
          TemperatureScale             "celsius"
          SRGBRendering                true
          ToneMappingExposure          2.5
          ToneMappingMode              "Manual"
          LogSize                      1000
          AtmosphereSegmentCount       20
          AtmosphereExtinctionThreshold 2.0
        }
        "#;

        let mut cfg = CelestiaConfig::default();
        read_celestia_config_str(src, &mut cfg).map_err(|e| e.to_string())?;

        assert_eq!(
            cfg.paths.star_database_file,
            Some(PathBuf::from("data/stars.dat"))
        );
        assert_eq!(cfg.paths.star_catalog_files.len(), 2);
        assert_eq!(cfg.paths.solar_system_files.len(), 2);
        assert_eq!(cfg.paths.dso_catalog_files.len(), 2);
        assert_eq!(cfg.star_textures.default.as_deref(), Some("astar.*"));
        assert_eq!(
            cfg.star_textures
                .by_spectral_class
                .get(&SpectralClass::G)
                .map(String::as_str),
            Some("gstar.*")
        );
        assert_eq!(
            cfg.star_textures
                .by_spectral_class
                .get(&SpectralClass::D)
                .map(String::as_str),
            Some("whitedwarf.*")
        );
        assert_eq!(cfg.projection_mode, ProjectionMode::Fisheye);
        assert_eq!(cfg.viewport_effect, ViewportEffect::WarpMesh);
        assert_eq!(cfg.layout_direction, LayoutDirection::Rtl);
        assert_eq!(cfg.measurement_system, MeasurementSystem::Imperial);
        assert_eq!(cfg.temperature_scale, TemperatureScale::Celsius);
        assert!(cfg.render_details.output.srgb);
        assert_eq!(
            cfg.render_details.output.tone_mapping,
            ToneMappingMode::Manual
        );
        assert!((cfg.render_details.output.tone_mapping_exposure - 2.5).abs() < 1e-6);
        assert_eq!(cfg.console_log_rows, 1000);
        // Clamped and out-of-range fallback verified
        assert_eq!(cfg.render_details.atmosphere.segment_count, 16);
        assert!((cfg.render_details.atmosphere.extinction_threshold - 0.000_125).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn tone_mapping_configuration_matches_upstream_loader_validation() -> Result<(), String> {
        let cases = [
            ("Off", ToneMappingMode::None),
            ("Manual", ToneMappingMode::Manual),
            ("Exponential", ToneMappingMode::Manual),
            ("aces", ToneMappingMode::Aces),
            ("rEiNhArD", ToneMappingMode::Reinhard),
            ("Unknown", ToneMappingMode::Aces),
        ];

        for (name, expected) in cases {
            let mut cfg = CelestiaConfig::default();
            cfg.render_details.output.tone_mapping = ToneMappingMode::Aces;
            let src = format!("Configuration {{ ToneMappingMode \"{name}\" }}");
            read_celestia_config_str(&src, &mut cfg).map_err(|e| e.to_string())?;
            assert_eq!(
                cfg.render_details.output.tone_mapping, expected,
                "mode={name}"
            );
        }
        Ok(())
    }

    #[test]
    fn msaa_configuration_separates_scene_and_present_targets() -> Result<(), String> {
        let cases = [
            ("AntialiasingSamples 4", 4_u32, 1_u32),
            ("AntialiasingSamples 4 SceneAntialiasingSamples 1", 1, 1),
            ("AntialiasingSamples 4 PresentAntialiasingSamples 2", 4, 2),
            (
                "AntialiasingSamples 4 SceneAntialiasingSamples 8 PresentAntialiasingSamples 2",
                8,
                2,
            ),
        ];

        for (settings, expected_scene, expected_present) in cases {
            let mut cfg = CelestiaConfig::default();
            let src = format!("Configuration {{ {settings} }}");
            read_celestia_config_str(&src, &mut cfg).map_err(|e| e.to_string())?;
            assert_eq!(cfg.render_details.scene_aa_samples(), expected_scene);
            assert_eq!(
                cfg.render_details.output.present_aa_samples,
                expected_present
            );
        }

        // Layered config preserves explicit per-target overrides
        let mut layered = CelestiaConfig::default();
        read_celestia_config_str(
            "Configuration { AntialiasingSamples 4 SceneAntialiasingSamples 2 }",
            &mut layered,
        )
        .map_err(|e| e.to_string())?;
        read_celestia_config_str(
            "Configuration { AntialiasingSamples 8 PresentAntialiasingSamples 1 }",
            &mut layered,
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(layered.render_details.scene_aa_samples(), 2);
        assert_eq!(layered.render_details.output.present_aa_samples, 1);
        Ok(())
    }

    #[test]
    fn rejects_missing_configuration_header() {
        let mut cfg = CelestiaConfig::default();
        let err = read_celestia_config_str("NotConfig {}", &mut cfg);
        assert_eq!(
            err,
            Err(ConfigError::ExpectedConfigurationHeader { line: 1 })
        );
        assert!(
            err.err()
                .is_some_and(|e| e.to_string().contains("Configuration"))
        );
        assert!(
            read_celestia_config_file(Path::new("/nonexistent/celestia.cfg"), &mut cfg).is_err()
        );
    }

    #[test]
    fn applies_mouse_fonts_observer_star_psf_and_fade_settings() -> Result<(), String> {
        let src = r#"
        Configuration {
            Font "Custom.ttf,11"
            LabelFont "Label.ttf,10"
            TitleFont "Title.ttf,16"
            RotateAcceleration 90.0
            MouseRotationSensitivity 2.0
            ReverseMouseWheel true
            RayBasedDragging true
            FocusZooming true
            AlignCameraToSurfaceOnLand true
            OrbitWindowEnd 0.25
            OrbitPeriodsShown 2.0
            LinearFadeFraction 0.5
            FaintestVisibleMagnitude 7.5
            RenderAsterismsFadeStartDist 500.0
            RenderAsterismsFadeEndDist 50000.0
            RenderBoundariesFadeStartDist 5.0
            RenderBoundariesFadeEndDist 15.0
            LabelConstellationsFadeStartDist 400.0
            LabelConstellationsFadeEndDist 40000.0
            ShadowTextureSize 512
            EclipseTextureSize 256
            TextureAnisotropy 16
            OrbitPathSamplePoints 200
            CloudSegmentCount 4
            SeparateRayleighMieScaleHeights true
            SolarSystemMaxDistance 5.0
            ShadowMapSize 1024
            IgnoreGLExtensions [ "GL_EXT_foo" ]
            StarPointRadius 3.0
            StarOptimization 0.2
            StarMaxIrradiance 0.0
            StarDimClipFactor 25.0
            StarExposure 50.0
            X264EncoderOptions "crf=18"
            FFVHEncoderOptions "pred=left"
            ScriptSystemAccessPolicy "deny"
        }
        "#;
        let mut cfg = CelestiaConfig::default();
        read_celestia_config_str(src, &mut cfg).map_err(|e| e.to_string())?;
        assert_eq!(cfg.fonts.main_font, "Custom.ttf,11");
        assert!(cfg.mouse.reverse_wheel && cfg.mouse.ray_based_dragging && cfg.mouse.focus_zooming);
        assert!(cfg.observer.align_camera_to_surface_on_land);
        assert_eq!(cfg.render_details.textures.shadow_size, 512);
        assert_eq!(cfg.render_details.textures.anisotropy, 16);
        assert_eq!(cfg.render_details.ignore_gl_extensions, vec!["GL_EXT_foo"]);
        assert!((cfg.render_details.stars.point_radius - 3.0).abs() < 1e-6);
        assert!(cfg.render_details.stars.max_irradiance.abs() < 1e-6);
        assert_eq!(
            cfg.script_system_access_policy,
            ScriptSystemAccessPolicy::Deny
        );
        Ok(())
    }
}
