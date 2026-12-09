//! High-level catalog orchestration loading `celestia.cfg` and all configured datasets.
//!
//! Supports deterministic in-memory or filesystem loading via [`AssetSource`] and clean
//! retry/recovery on failed star catalog initialization (matching `loader_validation_test.cpp`).

use std::path::Path;

use alestia_engine::{
    AsterismList, ConstellationBoundaries, DsoDatabase, SolarSystemCatalog, StarCatalog,
    StarDatabase, UserCategoryManager,
};

use crate::config::{CelestiaConfig, ConfigError, read_celestia_config_str};
use crate::loaders::dsc_loader::{load_asterisms, load_boundaries, load_dsc};
use crate::loaders::ssc_loader::load_ssc;
use crate::loaders::star_loader::{
    StcLoaderState, load_cross_index, load_star_names, load_stars_dat, load_stc,
};
use crate::loaders::{AssetSource, Diagnostic, LoaderError};

/// Complete loaded astronomical catalog set assembled from `celestia.cfg`.
#[derive(Clone, Debug, Default)]
pub struct UniverseCatalog {
    /// Active parsed configuration.
    pub config: CelestiaConfig,
    /// Loaded stars, barycenters, names, and HD/SAO cross-indices.
    pub stars: StarDatabase,
    /// Loaded solar-system bodies, rings, atmospheres, timelines, and locations.
    pub solar_system: SolarSystemCatalog,
    /// Loaded deep-sky objects.
    pub dsos: DsoDatabase,
    /// Loaded constellation asterisms.
    pub asterisms: AsterismList,
    /// Loaded constellation boundaries.
    pub boundaries: ConstellationBoundaries,
    /// Hierarchical user categories across stars, bodies, and DSOs.
    pub categories: UserCategoryManager,
    /// Non-fatal warnings/errors collected during catalog loading.
    pub diagnostics: Vec<Diagnostic>,
}

/// Summary statistics for a loaded [`UniverseCatalog`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogStats {
    /// Number of loaded stars and stellar barycenters.
    pub stars: usize,
    /// Number of loaded solar-system bodies.
    pub bodies: usize,
    /// Number of loaded deep-sky objects.
    pub dsos: usize,
    /// Number of loaded asterisms.
    pub asterisms: usize,
    /// Number of loaded constellation boundary polylines.
    pub boundary_chains: usize,
    /// Number of active user categories.
    pub categories: usize,
    /// Number of non-fatal diagnostics emitted.
    pub diagnostics: usize,
}

impl UniverseCatalog {
    /// Return summary counts across all loaded catalog subsystems.
    #[must_use]
    pub fn stats(&self) -> CatalogStats {
        CatalogStats {
            stars: self.stars.len(),
            bodies: self.solar_system.len(),
            dsos: self.dsos.len(),
            asterisms: self.asterisms.len(),
            boundary_chains: self.boundaries.len(),
            categories: self.categories.active().len(),
            diagnostics: self.diagnostics.len(),
        }
    }
}

/// Orchestrator owning the active [`UniverseCatalog`] with atomic retry semantics.
#[derive(Clone, Debug, Default)]
pub struct CatalogSession {
    catalog: Option<UniverseCatalog>,
}

impl CatalogSession {
    /// Create an uninitialized [`CatalogSession`].
    #[must_use]
    pub const fn new() -> Self {
        Self { catalog: None }
    }

    /// Borrow the loaded [`UniverseCatalog`], if initialization succeeded.
    #[must_use]
    pub const fn catalog(&self) -> Option<&UniverseCatalog> {
        self.catalog.as_ref()
    }

    /// Load a `celestia.cfg` asset and all catalogs it references from `assets`.
    ///
    /// If loading fails (for example due to a missing or truncated `stars.dat`), the session
    /// remains cleanly uninitialized (or unchanged) so a subsequent call with a fallback
    /// configuration can succeed.
    ///
    /// # Errors
    /// Returns [`LoaderError`] if the configuration file or a required binary star database fails.
    pub fn init_from_config(
        &mut self,
        config_path: &Path,
        assets: &dyn AssetSource,
    ) -> Result<&UniverseCatalog, LoaderError> {
        let cfg_text = assets.read_string(config_path)?;
        let mut config = CelestiaConfig::default();
        read_celestia_config_str(&cfg_text, &mut config).map_err(config_error_to_loader)?;

        let loaded = load_universe_catalog(config, assets)?;
        self.catalog = Some(loaded);
        // Safe: `self.catalog` was just set to `Some` on the previous line.
        self.catalog
            .as_ref()
            .ok_or_else(|| LoaderError::InvalidFormat(String::from("catalog unavailable")))
    }
}

fn config_error_to_loader(err: ConfigError) -> LoaderError {
    match err {
        ConfigError::Io(msg) => LoaderError::Io(msg),
        ConfigError::Parse(parse_err) => LoaderError::Parse(parse_err),
        other => LoaderError::InvalidFormat(other.to_string()),
    }
}

/// Load every dataset referenced by `config` using `assets`.
///
/// # Errors
/// Returns [`LoaderError`] if a configured star database (`StarDatabase`) is missing or corrupt,
/// or if a catalog contains a fatal syntax error.
pub fn load_universe_catalog(
    config: CelestiaConfig,
    assets: &dyn AssetSource,
) -> Result<UniverseCatalog, LoaderError> {
    let mut stars = StarDatabase::new();
    let mut solar_system = SolarSystemCatalog::new();
    let mut dsos = DsoDatabase::new();
    let mut categories = UserCategoryManager::new();
    let mut diagnostics = Vec::new();

    if let Some(star_dat_path) = &config.paths.star_database_file {
        let bytes = assets.read_bytes(star_dat_path)?;
        load_stars_dat(&bytes, &mut stars, &mut diagnostics)?;
    }

    if let Some(names_path) = &config.paths.star_names_file {
        let text = assets.read_string(names_path)?;
        load_star_names(&text, stars.names_mut())?;
    }

    if let Some(hd_path) = &config.paths.hd_cross_index_file {
        let bytes = assets.read_bytes(hd_path)?;
        load_cross_index(&bytes, StarCatalog::HenryDraper, stars.names_mut())?;
    }

    if let Some(sao_path) = &config.paths.sao_cross_index_file {
        let bytes = assets.read_bytes(sao_path)?;
        load_cross_index(&bytes, StarCatalog::Sao, stars.names_mut())?;
    }

    let mut stc_state = StcLoaderState::new();
    for stc_path in &config.paths.star_catalog_files {
        let text = assets.read_string(stc_path)?;
        let domain = stc_path.to_string_lossy();
        load_stc(
            &text,
            &mut stars,
            &mut categories,
            &mut stc_state,
            &mut diagnostics,
            &domain,
        )?;
    }

    for ssc_path in &config.paths.solar_system_files {
        let text = assets.read_string(ssc_path)?;
        let domain = ssc_path.to_string_lossy();
        load_ssc(
            &text,
            &mut solar_system,
            &mut categories,
            &mut diagnostics,
            &domain,
        )?;
    }

    for dsc_path in &config.paths.dso_catalog_files {
        let text = assets.read_string(dsc_path)?;
        let domain = dsc_path.to_string_lossy();
        load_dsc(&text, &mut dsos, &mut categories, &mut diagnostics, &domain)?;
    }

    let asterisms = if let Some(ast_path) = &config.paths.asterisms_file {
        let text = assets.read_string(ast_path)?;
        load_asterisms(&text, &stars, &mut diagnostics)?
    } else {
        AsterismList::new()
    };

    let boundaries = if let Some(bound_path) = &config.paths.boundaries_file {
        let text = assets.read_string(bound_path)?;
        load_boundaries(&text)
    } else {
        ConstellationBoundaries::default()
    };

    Ok(UniverseCatalog {
        config,
        stars,
        solar_system,
        dsos,
        asterisms,
        boundaries,
        categories,
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use alestia_engine::StellarClass;
    use alestia_util::BinaryWriter;

    use crate::loaders::MemoryAssetSource;
    use crate::loaders::star_loader::{STARSDAT_MAGIC, STARSDAT_VERSION_V1};

    use super::*;

    #[test]
    fn session_can_retry_after_missing_or_truncated_star_catalog() -> Result<(), String> {
        let mut assets = MemoryAssetSource::new();
        assets.insert(
            "invalid.cfg",
            r#"Configuration { StarDatabase "data/stars.dat" }"#,
        );
        assets.insert("fallback.cfg", "Configuration {}");

        // Missing star catalog -> fails, then fallback succeeds
        let mut session = CatalogSession::new();
        assert!(
            session
                .init_from_config(Path::new("invalid.cfg"), &assets)
                .is_err()
        );
        assert!(session.catalog().is_none());
        let ok = session
            .init_from_config(Path::new("fallback.cfg"), &assets)
            .map_err(|e| e.to_string())?;
        assert_eq!(ok.stats().stars, 0);

        // Truncated star catalog -> fails, then fallback succeeds
        assets.insert("data/stars.dat", b"CELSTARS".to_vec());
        let mut session2 = CatalogSession::new();
        assert!(
            session2
                .init_from_config(Path::new("invalid.cfg"), &assets)
                .is_err()
        );
        assert!(session2.catalog().is_none());
        session2
            .init_from_config(Path::new("fallback.cfg"), &assets)
            .map_err(|e| e.to_string())?;
        assert!(session2.catalog().is_some());

        // Repeated failures leave session uninitialized
        let mut session3 = CatalogSession::new();
        assert!(
            session3
                .init_from_config(Path::new("invalid.cfg"), &assets)
                .is_err()
        );
        assert!(
            session3
                .init_from_config(Path::new("invalid.cfg"), &assets)
                .is_err()
        );
        assert!(session3.catalog().is_none());
        Ok(())
    }

    #[test]
    fn end_to_end_universe_catalog_load_reports_stats() -> Result<(), String> {
        let mut w = BinaryWriter::new();
        w.write_bytes(STARSDAT_MAGIC);
        w.write_le_u16(STARSDAT_VERSION_V1);
        w.write_le_u32(2);
        for (cat, pos) in [
            (32349_u32, [-1.6_f32, 8.1, -2.5]),
            (24436_u32, [10.0, 20.0, 30.0]),
        ] {
            w.write_le_u32(cat);
            w.write_le_f32(pos[0]);
            w.write_le_f32(pos[1]);
            w.write_le_f32(pos[2]);
            w.write_bytes(&360_i16.to_le_bytes());
            w.write_le_u16(StellarClass::parse("A1V").pack_v1());
        }

        let mut assets = MemoryAssetSource::new();
        assets.insert(
            "celestia.cfg",
            r#"
            Configuration {
                StarDatabase "data/stars.dat"
                StarNameDatabase "data/starnames.dat"
                StarCatalogs [ "data/near.stc" ]
                SolarSystemCatalogs [ "data/solarsys.ssc" ]
                DeepSkyCatalogs [ "data/galaxies.dsc" ]
                AsterismsFile "data/asterisms.dat"
                BoundariesFile "data/boundaries.dat"
            }
            "#,
        );
        assets.insert("data/stars.dat", w.into_inner());
        assets.insert("data/starnames.dat", "32349:Sirius:ALF CMa\n24436:Rigel\n");
        assets.insert(
            "data/near.stc",
            r#"Modify 32349 { Category "Bright Stars" }"#,
        );
        assets.insert(
            "data/solarsys.ssc",
            r#""Earth" "Sol" { Class "planet" Radius 6378.137 }"#,
        );
        assets.insert(
            "data/galaxies.dsc",
            r#"Galaxy "M 31" { RA 0.71 Dec 41.27 Distance 2.5e6 Radius 110000 Type "Sb" }"#,
        );
        assets.insert("data/asterisms.dat", r#""Winter" [ [ "Sirius" "Rigel" ] ]"#);
        assets.insert("data/boundaries.dat", "0.0 +20.0 AND O\n1.0 +20.0 AND O\n");

        let mut session = CatalogSession::new();
        let catalog = session
            .init_from_config(Path::new("celestia.cfg"), &assets)
            .map_err(|e| e.to_string())?;
        let stats = catalog.stats();
        assert_eq!(stats.stars, 2);
        assert_eq!(stats.bodies, 1);
        assert_eq!(stats.dsos, 1);
        assert_eq!(stats.asterisms, 1);
        assert_eq!(stats.boundary_chains, 1);
        assert_eq!(stats.categories, 1);
        assert_eq!(stats.diagnostics, 0);
        Ok(())
    }
}
