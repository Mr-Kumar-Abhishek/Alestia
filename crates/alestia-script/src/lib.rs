#![deny(unsafe_code)]
//! Legacy `.cel` command and sandboxed `.celx` Lua scripting runtime for Alestia
//! (`FR-039`, `FR-040`, `FR-041`).
//!
//! ```
//! use alestia_script::{LegacyScriptRunner, ScriptHost, ScriptStatus};
//!
//! let mut host = ScriptHost::with_standard_universe();
//! let mut runner = LegacyScriptRunner::from_source(r#"{ select { object "Sol/Mars" } verbosity { level 1 } }"#).unwrap_or_else(|_| LegacyScriptRunner::new(Vec::new()));
//! assert_eq!(runner.tick(&mut host, 0.1), ScriptStatus::Finished);
//! assert_eq!(host.verbosity, 1);
//! ```

#[cfg(feature = "celx")]
pub mod celx;
pub mod host;
pub mod legacy;

#[cfg(feature = "celx")]
pub use celx::{CelxError, CelxRunner, SandboxLimits};
pub use host::{
    PrintedMessage, SafeGlState, ScriptHost, ScriptMarker, ScriptObject, ScriptObjectKind,
    ScriptOverlayCommand, ScriptPhase,
};
pub use legacy::{CelCommand, CelParseError, LegacyScriptRunner, ScriptStatus, parse_cel_script};

/// Crate version string.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Direct workspace dependency crate versions.
pub const DEPENDENCY_VERSIONS: &[&str] = &[
    alestia_astro::CRATE_VERSION,
    alestia_engine::CRATE_VERSION,
    alestia_math::CRATE_VERSION,
    alestia_util::CRATE_VERSION,
];
