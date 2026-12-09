//! `ToolError` formatting/source and CLI argument-validation integration tests (`US-S12-01`).

use std::error::Error;
use std::fs;
use std::io;
use std::path::PathBuf;

use alestia_core::LoaderError;
use alestia_ephem::sampled::SampleError;
use alestia_model::ModelError;
use alestia_tools::cli::USAGE;
use alestia_tools::{ToolError, run_cli};
use alestia_util::BinaryError;

fn temp_file(tag: &str, ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "alestia_tools_cli_{tag}_{}.{ext}",
        std::process::id()
    ))
}

#[test]
fn tool_error_display_source_and_from_conversions() {
    let io_err = ToolError::from(io::Error::new(io::ErrorKind::NotFound, "missing file"));
    assert!(io_err.to_string().contains("I/O error"));
    assert!(io_err.source().is_some());

    let arg_err = ToolError::InvalidArgument(String::from("bad flag"));
    assert!(arg_err.to_string().contains("invalid argument: bad flag"));
    assert!(arg_err.source().is_none());

    let model_err = ToolError::from(ModelError::InvalidFormat(String::from("bad cmod")));
    assert!(model_err.to_string().contains("model error"));
    assert!(model_err.source().is_some());

    let sample_err = ToolError::from(SampleError::EmptySamples);
    assert!(sample_err.to_string().contains("trajectory sample error"));
    assert!(sample_err.source().is_some());

    let loader_err = ToolError::from(LoaderError::InvalidFormat(String::from("bad stc")));
    assert!(loader_err.to_string().contains("catalog loader error"));
    assert!(loader_err.source().is_some());

    let bin_err = ToolError::from(BinaryError::UnexpectedEof {
        needed: 4,
        remaining: 1,
    });
    assert!(bin_err.to_string().contains("binary codec error"));
    assert!(bin_err.source().is_some());

    let feat_err = ToolError::FeatureDisabled("spice");
    assert!(feat_err.to_string().contains("--features spice"));
    assert!(feat_err.source().is_none());
}

fn s(v: &str) -> String {
    String::from(v)
}

#[test]
fn cli_validates_flags_subcommands_and_catalog_stats() -> Result<(), ToolError> {
    assert_eq!(run_cli(&[])?, USAGE);
    assert_eq!(run_cli(&[s("-h")])?, USAGE);
    assert!(run_cli(&[s("-V")])?.starts_with("alestia-tools "));

    let bad_invocations: &[&[&str]] = &[
        &["no-such-command"],
        &["3dstocmod", "--bogus"],
        &["3dstocmod", "only_one.3ds"],
        &["cmodfix", "--bogus"],
        &["cmodfix", "--weld-epsilon"],
        &["cmodfix", "--weld-epsilon", "not-a-float", "a", "b"],
        &["cmodfix", "only_one.cmod"],
        &["cmodsphere", "--bogus"],
        &["cmodsphere", "--texture"],
        &["cmodsphere", "--slices"],
        &["cmodsphere", "--slices", "nope", "out.cmod"],
        &["cmodsphere"],
        &["xyzv2bin", "--bogus"],
        &["xyzv2bin", "only_one.xyzv"],
        &["bin2xyzv", "only_one.xyzvbin"],
        &["stardb"],
        &["stardb", "bogus"],
        &["stardb", "build", "--bogus"],
        &["stardb", "build", "only_one.stc"],
        &["stardb", "dump"],
        &["xindex"],
        &["xindex", "bogus"],
        &["xindex", "build", "only_one.txt"],
        &["xindex", "dump"],
        &["profile", "--bogus"],
        &["profile", "--stars", "bad"],
        &["audit", "--bogus"],
        &["audit", "dir_a", "dir_b"],
        &["sbom", "--bogus"],
        &["sbom", "--version"],
        &["sbom", "--output"],
        &["sbom", "lock_a", "lock_b"],
    ];

    for cmd in bad_invocations {
        let argv: Vec<String> = cmd.iter().copied().map(String::from).collect();
        assert!(
            matches!(run_cli(&argv), Err(ToolError::InvalidArgument(_))),
            "expected InvalidArgument for {cmd:?}"
        );
    }

    // Minimal catalog-stats round-trip via temp celestia.cfg.
    let cfg_path = temp_file("stats", "cfg");
    fs::write(&cfg_path, "Configuration {\n}\n")?;
    let stats_out = run_cli(&[s("catalog-stats"), cfg_path.to_string_lossy().into_owned()])?;
    assert!(stats_out.contains("Alestia Catalog Statistics"));
    let _ = fs::remove_file(&cfg_path);
    Ok(())
}
