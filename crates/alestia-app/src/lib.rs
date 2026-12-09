#![deny(unsafe_code)]
//! Cross-platform desktop application shell, split-screen `ViewManager`, localized
//! HUD telemetry, object browsers, Eclipse/GoTo/Time dialogs, and optional media
//! capture for Alestia (`FR-042`..`FR-044`, `NFR-006`).
//!
//! ```
//! use alestia_app::{LocalizationCatalog, format_temperature};
//! use alestia_core::TemperatureScale;
//!
//! assert_eq!(format_temperature(273.15, TemperatureScale::Celsius), "0.0 °C");
//! assert_eq!(LocalizationCatalog::english().tr("hud.distance"), "Distance");
//! ```

pub mod browsers;
pub mod cli;
pub mod dialogs;
pub mod hud;
pub mod media;
pub mod views;

pub use browsers::{
    Bookmark, DsoBrowser, DsoBrowserEntry, SolarSystemBrowser, SolarSystemNode, StarBrowser,
    StarBrowserEntry, StarBrowserFilter, TourDestination, TourGuide, parse_favorites_cel,
    write_favorites_cel,
};
pub use cli::{CliArgs, write_headless_screenshot};
pub use dialogs::{EclipseFinderDialog, GotoObjectDialog, SetTimeDialog};
pub use hud::{
    HudOverlay, HudTelemetry, LocalizationCatalog, format_distance, format_hud_overlay,
    format_speed, format_temperature,
};
pub use views::{
    AppNavigationController, InputEvent, KeyCode, Modifiers, SplitDirection, ViewManager, ViewPane,
    ViewportRect,
};

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");
