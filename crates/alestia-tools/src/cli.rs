//! Command-line argument dispatcher for `alestia-tools`.

use std::fs;
use std::path::{Path, PathBuf};

use alestia_core::{CatalogSession, FsAssetSource};

use crate::audit::audit_workspace;
use crate::cmod_tools::{
    CmodFixOptions, CmodFormat, CmodSphereOptions, ThreeDsToCmodOptions,
    convert_3ds_bytes_to_cmod_bytes, fix_cmod_bytes, generate_cmod_sphere_bytes,
};
use crate::error::ToolError;
use crate::profiler::{ProfileConfig, run_frame_budget_profile};
use crate::sbom::generate_sbom_from_lockfile;
use crate::stardb_tools::{
    StarDbVersion, compile_stc_to_stars_dat, dump_cross_index, dump_stars_dat,
    parse_cross_index_text, write_cross_index,
};
use crate::traj_tools::{Endianness, bin_to_xyzv, xyzv_to_bin};

/// Help banner displayed for `--help`, `-h`, `help`, or empty invocations.
pub const USAGE: &str = "\
alestia-tools — Offline asset compilers, converters, and diagnostics for Alestia

USAGE:
  alestia-tools <subcommand> [options]

SUBCOMMANDS:
  catalog-stats [celestia.cfg]               Load a catalog config and print statistics
  3dstocmod <in.3ds> <out.cmod> [opts]       Convert a 3DS mesh into ASCII or binary CMOD
  cmodfix <in.cmod> <out.cmod> [opts]        Weld, normalize, and compute normals/tangents on CMOD
  cmodsphere <out.cmod> [opts]               Generate a UV-mapped tessellated sphere/ellipsoid CMOD
  xyzv2bin <in.xyzv> <out.xyzvbin> [--be]    Compile ASCII .xyzv trajectory into binary CELXYZV
  bin2xyzv <in.xyzvbin> <out.xyzv>           Decode binary CELXYZV trajectory back to ASCII .xyzv
  spice2xyzv --kernel <path> [...]           Validate SPICE kernel manifest (requires --features spice)
  stardb build <in.stc> <out.dat> [--v1|--v2] Compile .stc star catalog into binary stars.dat
  stardb dump <in.dat> [out.txt]             Dump binary stars.dat records as text
  xindex build <in.txt> <out.dat>            Compile text mapping into binary CELINDEX .dat
  xindex dump <in.dat> [out.txt]             Dump binary CELINDEX .dat records as text
  profile [--stars <n>] [--frames <n>] [--json] Run startup & frame-budget profile (NFR-001/004)
  audit [workspace_root] [--json]            Run safety, lint-policy, and deny.toml audit (NFR-003)
  sbom [Cargo.lock] [--version <v>] [-o <f>] Generate CycloneDX 1.5 JSON SBOM
  --version | -V                             Print version information
  --help | -h | help                         Show this message";

/// Execute an `alestia-tools` command given CLI arguments (excluding `argv[0]`).
///
/// Returns human-readable stdout text on success.
///
/// # Errors
/// Returns [`ToolError`] when arguments are malformed, I/O fails, or asset conversion fails.
pub fn run_cli(args: &[String]) -> Result<String, ToolError> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Ok(String::from(USAGE));
    };
    let rest = &args[1..];
    match cmd {
        "help" | "--help" | "-h" => Ok(String::from(USAGE)),
        "--version" | "-V" => Ok(format!("alestia-tools {}", crate::CRATE_VERSION)),
        "catalog-stats" => run_catalog_stats(rest),
        "3dstocmod" => run_3dstocmod(rest),
        "cmodfix" => run_cmodfix(rest),
        "cmodsphere" => run_cmodsphere(rest),
        "xyzv2bin" => run_xyzv2bin(rest),
        "bin2xyzv" => run_bin2xyzv(rest),
        "spice2xyzv" => run_spice2xyzv(rest),
        "stardb" => run_stardb(rest),
        "xindex" => run_xindex(rest),
        "profile" => run_profile(rest),
        "audit" => run_audit(rest),
        "sbom" => run_sbom(rest),
        other => Err(ToolError::InvalidArgument(format!(
            "unknown subcommand '{other}' (run `alestia-tools --help` for usage)"
        ))),
    }
}

fn run_catalog_stats(args: &[String]) -> Result<String, ToolError> {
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
    let catalog = session.init_from_config(&file_name, &assets)?;
    let stats = catalog.stats();
    Ok(format!(
        "Alestia Catalog Statistics ({})\n\
         \x20 Stars:           {}\n\
         \x20 Solar bodies:    {}\n\
         \x20 Deep-sky objs:   {}\n\
         \x20 Asterisms:       {}\n\
         \x20 Boundary chains: {}\n\
         \x20 Categories:      {}\n\
         \x20 Diagnostics:     {}",
        config_path.display(),
        stats.stars,
        stats.bodies,
        stats.dsos,
        stats.asterisms,
        stats.boundary_chains,
        stats.categories,
        stats.diagnostics,
    ))
}

fn run_3dstocmod(args: &[String]) -> Result<String, ToolError> {
    let mut positional: Vec<&str> = Vec::new();
    let mut opts = ThreeDsToCmodOptions::default();

    for arg in args {
        match arg.as_str() {
            "--binary" | "-b" => opts.format = CmodFormat::Binary,
            "--ascii" | "-a" => opts.format = CmodFormat::Ascii,
            "--no-normals" => opts.generate_normals = false,
            "--no-transforms" => opts.apply_transforms = false,
            "--weld" | "-w" => opts.weld_vertices = true,
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "3dstocmod: unknown flag '{flag}'"
                )));
            }
            val => positional.push(val),
        }
    }

    if positional.len() != 2 {
        return Err(ToolError::InvalidArgument(String::from(
            "3dstocmod expects <input.3ds> <output.cmod>",
        )));
    }

    let input_path = Path::new(positional[0]);
    let output_path = Path::new(positional[1]);
    let raw = fs::read(input_path)?;
    let out = convert_3ds_bytes_to_cmod_bytes(&raw, &opts)?;
    fs::write(output_path, &out)?;
    Ok(format!(
        "3dstocmod: wrote {} bytes to {}",
        out.len(),
        output_path.display()
    ))
}

fn run_cmodfix(args: &[String]) -> Result<String, ToolError> {
    let mut positional: Vec<&str> = Vec::new();
    let mut opts = CmodFixOptions::default();
    let mut idx = 0_usize;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "--binary" | "-b" => opts.format = CmodFormat::Binary,
            "--ascii" | "-a" => opts.format = CmodFormat::Ascii,
            "--weld" | "-w" => opts.weld_vertices = true,
            "--normals" | "-n" => opts.generate_normals = true,
            "--tangents" | "-t" => opts.generate_tangents = true,
            "--normalize" | "-u" => opts.normalize_bounds = true,
            "--keep-degenerate" => opts.remove_degenerate = false,
            "--weld-epsilon" => {
                opts.weld_epsilon = parse_next_f32(args, &mut idx, "--weld-epsilon")?;
            }
            "--crease-angle" | "-c" => {
                opts.crease_angle_deg = parse_next_f32(args, &mut idx, arg)?;
            }
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "cmodfix: unknown flag '{flag}'"
                )));
            }
            val => positional.push(val),
        }
        idx += 1;
    }

    if positional.len() != 2 {
        return Err(ToolError::InvalidArgument(String::from(
            "cmodfix expects <input.cmod> <output.cmod>",
        )));
    }

    let input_path = Path::new(positional[0]);
    let output_path = Path::new(positional[1]);
    let raw = fs::read(input_path)?;
    let out = fix_cmod_bytes(&raw, &opts)?;
    fs::write(output_path, &out)?;
    Ok(format!(
        "cmodfix: wrote {} bytes to {}",
        out.len(),
        output_path.display()
    ))
}

fn run_cmodsphere(args: &[String]) -> Result<String, ToolError> {
    let mut positional: Vec<&str> = Vec::new();
    let mut opts = CmodSphereOptions::default();
    let mut idx = 0_usize;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "--binary" | "-b" => opts.format = CmodFormat::Binary,
            "--ascii" | "-a" => opts.format = CmodFormat::Ascii,
            "--tangents" | "-t" => opts.include_tangents = true,
            "--slices" => opts.slices = parse_next_u32(args, &mut idx, "--slices")?,
            "--stacks" => opts.stacks = parse_next_u32(args, &mut idx, "--stacks")?,
            "--radius" => opts.radius = parse_next_f32(args, &mut idx, "--radius")?,
            "--oblateness" => opts.oblateness = parse_next_f32(args, &mut idx, "--oblateness")?,
            "--texture" => {
                idx += 1;
                let tex = args.get(idx).ok_or_else(|| {
                    ToolError::InvalidArgument(String::from("--texture requires a value"))
                })?;
                opts.texture = Some(tex.clone());
            }
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "cmodsphere: unknown flag '{flag}'"
                )));
            }
            val => positional.push(val),
        }
        idx += 1;
    }

    if positional.len() != 1 {
        return Err(ToolError::InvalidArgument(String::from(
            "cmodsphere expects <output.cmod>",
        )));
    }

    let output_path = Path::new(positional[0]);
    let out = generate_cmod_sphere_bytes(&opts)?;
    fs::write(output_path, &out)?;
    Ok(format!(
        "cmodsphere: wrote {} bytes to {}",
        out.len(),
        output_path.display()
    ))
}

fn run_xyzv2bin(args: &[String]) -> Result<String, ToolError> {
    let mut positional: Vec<&str> = Vec::new();
    let mut endianness = Endianness::Little;

    for arg in args {
        match arg.as_str() {
            "--big-endian" | "--be" => endianness = Endianness::Big,
            "--little-endian" | "--le" => endianness = Endianness::Little,
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "xyzv2bin: unknown flag '{flag}'"
                )));
            }
            val => positional.push(val),
        }
    }

    if positional.len() != 2 {
        return Err(ToolError::InvalidArgument(String::from(
            "xyzv2bin expects <input.xyzv> <output.xyzvbin>",
        )));
    }

    let ascii = fs::read_to_string(positional[0])?;
    let bin = xyzv_to_bin(&ascii, endianness)?;
    fs::write(positional[1], &bin)?;
    Ok(format!(
        "xyzv2bin: wrote {} bytes to {}",
        bin.len(),
        positional[1]
    ))
}

fn run_bin2xyzv(args: &[String]) -> Result<String, ToolError> {
    if args.len() != 2 {
        return Err(ToolError::InvalidArgument(String::from(
            "bin2xyzv expects <input.xyzvbin> <output.xyzv>",
        )));
    }
    let bin = fs::read(&args[0])?;
    let ascii = bin_to_xyzv(&bin)?;
    fs::write(&args[1], &ascii)?;
    Ok(format!(
        "bin2xyzv: wrote {} bytes to {}",
        ascii.len(),
        args[1]
    ))
}

#[cfg(feature = "spice")]
fn run_spice2xyzv(args: &[String]) -> Result<String, ToolError> {
    let mut kernels: Vec<&str> = Vec::new();
    let mut idx = 0_usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--kernel" | "-k" => {
                idx += 1;
                let k = args.get(idx).ok_or_else(|| {
                    ToolError::InvalidArgument(String::from("--kernel requires a path"))
                })?;
                kernels.push(k.as_str());
            }
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "spice2xyzv: unknown flag '{flag}'"
                )));
            }
            val => kernels.push(val),
        }
        idx += 1;
    }
    let manifest = crate::traj_tools::build_spice_manifest(&kernels)?;
    Ok(format!(
        "spice2xyzv: validated SPICE manifest with {} kernel(s)",
        manifest.entries().len()
    ))
}

#[cfg(not(feature = "spice"))]
fn run_spice2xyzv(_args: &[String]) -> Result<String, ToolError> {
    Err(ToolError::FeatureDisabled("spice"))
}

fn run_stardb(args: &[String]) -> Result<String, ToolError> {
    let Some(mode) = args.first().map(String::as_str) else {
        return Err(ToolError::InvalidArgument(String::from(
            "stardb expects 'build' or 'dump'",
        )));
    };
    let rest = &args[1..];
    match mode {
        "build" => {
            let mut positional: Vec<&str> = Vec::new();
            let mut version = StarDbVersion::V2;
            for arg in rest {
                match arg.as_str() {
                    "--v1" => version = StarDbVersion::V1,
                    "--v2" => version = StarDbVersion::V2,
                    flag if flag.starts_with('-') => {
                        return Err(ToolError::InvalidArgument(format!(
                            "stardb build: unknown flag '{flag}'"
                        )));
                    }
                    val => positional.push(val),
                }
            }
            if positional.len() != 2 {
                return Err(ToolError::InvalidArgument(String::from(
                    "stardb build expects <input.stc> <output.dat>",
                )));
            }
            let stc = fs::read_to_string(positional[0])?;
            let bytes = compile_stc_to_stars_dat(&stc, version)?;
            fs::write(positional[1], &bytes)?;
            Ok(format!(
                "stardb build: wrote {} bytes to {}",
                bytes.len(),
                positional[1]
            ))
        }
        "dump" => {
            if rest.is_empty() || rest.len() > 2 {
                return Err(ToolError::InvalidArgument(String::from(
                    "stardb dump expects <input.dat> [output.txt]",
                )));
            }
            let bytes = fs::read(&rest[0])?;
            let text = dump_stars_dat(&bytes)?;
            if let Some(out_path) = rest.get(1) {
                fs::write(out_path, &text)?;
                Ok(format!(
                    "stardb dump: wrote {} bytes to {out_path}",
                    text.len()
                ))
            } else {
                Ok(text)
            }
        }
        other => Err(ToolError::InvalidArgument(format!(
            "stardb: unknown subcommand '{other}' (expected 'build' or 'dump')"
        ))),
    }
}

fn run_xindex(args: &[String]) -> Result<String, ToolError> {
    let Some(mode) = args.first().map(String::as_str) else {
        return Err(ToolError::InvalidArgument(String::from(
            "xindex expects 'build' or 'dump'",
        )));
    };
    let rest = &args[1..];
    match mode {
        "build" => {
            if rest.len() != 2 {
                return Err(ToolError::InvalidArgument(String::from(
                    "xindex build expects <input.txt> <output.dat>",
                )));
            }
            let text = fs::read_to_string(&rest[0])?;
            let entries = parse_cross_index_text(&text)?;
            let bytes = write_cross_index(&entries)?;
            fs::write(&rest[1], &bytes)?;
            Ok(format!(
                "xindex build: wrote {} entries ({} bytes) to {}",
                entries.len(),
                bytes.len(),
                rest[1]
            ))
        }
        "dump" => {
            if rest.is_empty() || rest.len() > 2 {
                return Err(ToolError::InvalidArgument(String::from(
                    "xindex dump expects <input.dat> [output.txt]",
                )));
            }
            let bytes = fs::read(&rest[0])?;
            let text = dump_cross_index(&bytes)?;
            if let Some(out_path) = rest.get(1) {
                fs::write(out_path, &text)?;
                Ok(format!(
                    "xindex dump: wrote {} bytes to {out_path}",
                    text.len()
                ))
            } else {
                Ok(text)
            }
        }
        other => Err(ToolError::InvalidArgument(format!(
            "xindex: unknown subcommand '{other}' (expected 'build' or 'dump')"
        ))),
    }
}

fn run_profile(args: &[String]) -> Result<String, ToolError> {
    let mut cfg = ProfileConfig::default();
    let mut emit_json = false;
    let mut idx = 0_usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--stars" => cfg.star_count = parse_next_u32(args, &mut idx, "--stars")? as usize,
            "--frames" => cfg.frames = parse_next_u32(args, &mut idx, "--frames")? as usize,
            "--warmup" => {
                cfg.warmup_frames = parse_next_u32(args, &mut idx, "--warmup")? as usize;
            }
            "--json" => emit_json = true,
            flag => {
                return Err(ToolError::InvalidArgument(format!(
                    "profile: unknown option '{flag}'"
                )));
            }
        }
        idx += 1;
    }

    let report = run_frame_budget_profile(&cfg)?;
    if emit_json {
        Ok(report.to_json())
    } else {
        Ok(report.to_text())
    }
}

fn run_audit(args: &[String]) -> Result<String, ToolError> {
    let mut root: Option<&str> = None;
    let mut emit_json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => emit_json = true,
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "audit: unknown option '{flag}'"
                )));
            }
            path => {
                if root.is_some() {
                    return Err(ToolError::InvalidArgument(String::from(
                        "audit accepts at most one [workspace_root] argument",
                    )));
                }
                root = Some(path);
            }
        }
    }

    let report = audit_workspace(Path::new(root.unwrap_or(".")))?;
    let rendered = if emit_json {
        report.to_json()
    } else {
        report.to_text()
    };
    if report.is_clean() {
        Ok(rendered)
    } else {
        Err(ToolError::InvalidArgument(format!(
            "workspace audit failed with {} finding(s):\n{rendered}",
            report.findings.len()
        )))
    }
}

fn run_sbom(args: &[String]) -> Result<String, ToolError> {
    let mut lockfile: Option<&str> = None;
    let mut version = crate::CRATE_VERSION;
    let mut output_path: Option<&str> = None;
    let mut idx = 0_usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--version" => {
                idx += 1;
                version = args.get(idx).map(String::as_str).ok_or_else(|| {
                    ToolError::InvalidArgument(String::from("sbom: --version requires a value"))
                })?;
            }
            "--output" | "-o" => {
                idx += 1;
                let path = args.get(idx).map(String::as_str).ok_or_else(|| {
                    ToolError::InvalidArgument(String::from("sbom: --output requires a path"))
                })?;
                output_path = Some(path);
            }
            flag if flag.starts_with('-') => {
                return Err(ToolError::InvalidArgument(format!(
                    "sbom: unknown flag '{flag}'"
                )));
            }
            path => {
                if lockfile.is_some() {
                    return Err(ToolError::InvalidArgument(String::from(
                        "sbom accepts at most one [Cargo.lock] positional path",
                    )));
                }
                lockfile = Some(path);
            }
        }
        idx += 1;
    }

    let doc = generate_sbom_from_lockfile(Path::new(lockfile.unwrap_or("Cargo.lock")), version)?;
    let json = doc.to_cyclonedx_json();
    if let Some(out) = output_path {
        fs::write(out, &json)?;
        Ok(format!(
            "sbom: wrote {} components ({} bytes) to {out}",
            doc.components.len(),
            json.len()
        ))
    } else {
        Ok(json)
    }
}

fn parse_next_f32(args: &[String], idx: &mut usize, flag: &str) -> Result<f32, ToolError> {
    *idx += 1;
    let raw = args
        .get(*idx)
        .ok_or_else(|| ToolError::InvalidArgument(format!("{flag} requires a numeric value")))?;
    raw.parse::<f32>()
        .map_err(|_| ToolError::InvalidArgument(format!("{flag}: invalid f32 '{raw}'")))
}

fn parse_next_u32(args: &[String], idx: &mut usize, flag: &str) -> Result<u32, ToolError> {
    *idx += 1;
    let raw = args
        .get(*idx)
        .ok_or_else(|| ToolError::InvalidArgument(format!("{flag} requires an integer value")))?;
    raw.parse::<u32>()
        .map_err(|_| ToolError::InvalidArgument(format!("{flag}: invalid u32 '{raw}'")))
}
