#![forbid(unsafe_code)]
//! Offline CLI asset compilers and converters (`cmodfix`, `3dstocmod`, `xyzv2bin`, `stardb`)
//! and headless catalog inspection tools for Alestia.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use alestia_core::{CatalogSession, FsAssetSource};

fn main() -> ExitCode {
    let _ = (
        alestia_core::CRATE_VERSION,
        alestia_ephem::CRATE_VERSION,
        alestia_model::CRATE_VERSION,
    );

    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("catalog-stats") => run_catalog_stats(&args[1..]),
        _ => ExitCode::SUCCESS,
    }
}

fn run_catalog_stats(args: &[String]) -> ExitCode {
    let config_path = args
        .first()
        .map_or_else(|| PathBuf::from("celestia.cfg"), PathBuf::from);
    let root = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = config_path
        .file_name()
        .map_or_else(|| config_path.clone(), PathBuf::from);

    let assets = FsAssetSource::new(root);
    let mut session = CatalogSession::new();
    match session.init_from_config(&file_name, &assets) {
        Ok(catalog) => {
            let stats = catalog.stats();
            println!("Alestia Catalog Statistics ({})", config_path.display());
            println!("  Stars:           {}", stats.stars);
            println!("  Solar bodies:    {}", stats.bodies);
            println!("  Deep-sky objs:   {}", stats.dsos);
            println!("  Asterisms:       {}", stats.asterisms);
            println!("  Boundary chains: {}", stats.boundary_chains);
            println!("  Categories:      {}", stats.categories);
            println!("  Diagnostics:     {}", stats.diagnostics);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: failed to load {}: {err}", config_path.display());
            ExitCode::FAILURE
        }
    }
}
