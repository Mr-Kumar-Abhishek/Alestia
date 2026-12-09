//! `CycloneDX` 1.5 SBOM generation tests (`US-S12-05`).

use std::fs;
use std::path::PathBuf;

use alestia_tools::{ToolError, generate_sbom_from_lockfile, parse_cargo_lock, run_cli};

fn workspace_lockfile() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Cargo.lock")
}

#[test]
fn generates_cyclonedx_1_5_sbom_from_workspace_lockfile() -> Result<(), ToolError> {
    let doc = generate_sbom_from_lockfile(&workspace_lockfile(), "1.0.0-rc.1")?;
    assert_eq!(doc.root_name, "alestia");
    assert_eq!(doc.root_version, "1.0.0-rc.1");
    assert_eq!(doc.root_license, "GPL-2.0-or-later");
    assert!(doc.components.len() >= 50);
    assert!(doc.components.iter().any(|c| c.name == "alestia-tools"));
    assert!(doc.components.iter().any(|c| c.name == "wgpu"));
    assert!(doc.components.iter().any(|c| c.name == "piccolo"));

    let json = doc.to_cyclonedx_json();
    assert!(json.contains("\"bomFormat\": \"CycloneDX\""));
    assert!(json.contains("\"specVersion\": \"1.5\""));
    assert!(json.contains("\"expression\": \"GPL-2.0-or-later\""));
    assert!(json.contains("pkg:cargo/alestia-tools@"));
    assert!(json.contains("\"alg\": \"SHA-256\""));

    assert!(matches!(
        parse_cargo_lock("# empty lockfile"),
        Err(ToolError::InvalidArgument(_))
    ));
    Ok(())
}

#[test]
fn cli_sbom_writes_file_and_prints_json() -> Result<(), ToolError> {
    let lock = workspace_lockfile();
    let out_file =
        std::env::temp_dir().join(format!("alestia_sbom_{}.cdx.json", std::process::id()));

    let msg = run_cli(&[
        String::from("sbom"),
        lock.to_string_lossy().into_owned(),
        String::from("--version"),
        String::from("v1.0.0-rc.1"),
        String::from("--output"),
        out_file.to_string_lossy().into_owned(),
    ])?;
    assert!(msg.contains("sbom: wrote"));

    let written = fs::read_to_string(&out_file)?;
    assert!(written.contains("\"version\": \"v1.0.0-rc.1\""));
    assert!(written.contains("\"bomFormat\": \"CycloneDX\""));

    let _ = fs::remove_file(&out_file);
    Ok(())
}
