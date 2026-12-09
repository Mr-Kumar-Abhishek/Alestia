//! `CycloneDX` 1.5 JSON Software Bill of Materials (SBOM) generator (`US-S12-05`).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::error::ToolError;

/// Single crate entry parsed from `Cargo.lock`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockPackage {
    /// Crate name.
    pub name: String,
    /// `SemVer` version string.
    pub version: String,
    /// Optional registry source URL (absent for workspace members).
    pub source: Option<String>,
    /// Optional SHA-256 package checksum recorded by Cargo.
    pub checksum: Option<String>,
}

/// Structured `CycloneDX` 1.5 SBOM metadata and component list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SbomDocument {
    /// Root application name (e.g. `"alestia"`).
    pub root_name: String,
    /// Root release version/tag (e.g. `"1.0.0-rc.1"` or workspace version).
    pub root_version: String,
    /// Root SPDX license expression (e.g. `"GPL-2.0-or-later"`).
    pub root_license: String,
    /// Sorted list of workspace and transitive crate components.
    pub components: Vec<LockPackage>,
}

impl SbomDocument {
    /// Serialize the SBOM as a deterministic `CycloneDX` 1.5 JSON document.
    #[must_use]
    pub fn to_cyclonedx_json(&self) -> String {
        let mut out = String::with_capacity(self.components.len() * 192 + 512);
        let _ = writeln!(out, "{{");
        let _ = writeln!(out, "  \"bomFormat\": \"CycloneDX\",");
        let _ = writeln!(out, "  \"specVersion\": \"1.5\",");
        let _ = writeln!(out, "  \"version\": 1,");
        let _ = writeln!(out, "  \"metadata\": {{");
        let _ = writeln!(out, "    \"component\": {{");
        let _ = writeln!(out, "      \"type\": \"application\",");
        let _ = writeln!(out, "      \"name\": \"{}\",", escape_json(&self.root_name));
        let _ = writeln!(
            out,
            "      \"version\": \"{}\",",
            escape_json(&self.root_version)
        );
        let _ = writeln!(out, "      \"licenses\": [");
        let _ = writeln!(
            out,
            "        {{ \"expression\": \"{}\" }}",
            escape_json(&self.root_license)
        );
        let _ = writeln!(out, "      ]");
        let _ = writeln!(out, "    }}");
        let _ = writeln!(out, "  }},");
        let _ = writeln!(out, "  \"components\": [");
        for (i, pkg) in self.components.iter().enumerate() {
            let purl = format!("pkg:cargo/{}@{}", pkg.name, pkg.version);
            let _ = writeln!(out, "    {{");
            let _ = writeln!(out, "      \"type\": \"library\",");
            let _ = writeln!(out, "      \"name\": \"{}\",", escape_json(&pkg.name));
            let _ = writeln!(out, "      \"version\": \"{}\",", escape_json(&pkg.version));
            if let Some(checksum) = &pkg.checksum {
                let _ = writeln!(out, "      \"purl\": \"{}\",", escape_json(&purl));
                let _ = writeln!(
                    out,
                    "      \"hashes\": [{{ \"alg\": \"SHA-256\", \"content\": \"{}\" }}]",
                    escape_json(checksum)
                );
            } else {
                let _ = writeln!(out, "      \"purl\": \"{}\"", escape_json(&purl));
            }
            if i + 1 < self.components.len() {
                let _ = writeln!(out, "    }},");
            } else {
                let _ = writeln!(out, "    }}");
            }
        }
        let _ = writeln!(out, "  ]");
        let _ = write!(out, "}}");
        out
    }
}

/// Parse all `[[package]]` entries from a `Cargo.lock` string.
///
/// # Errors
/// Returns [`ToolError::InvalidArgument`] if zero package records are present.
pub fn parse_cargo_lock(lock_text: &str) -> Result<Vec<LockPackage>, ToolError> {
    let mut packages = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_version: Option<String> = None;
    let mut current_source: Option<String> = None;
    let mut current_checksum: Option<String> = None;
    let mut in_package = false;

    for raw_line in lock_text.lines() {
        let line = raw_line.trim();
        if line == "[[package]]" {
            flush_package(
                &mut packages,
                &mut current_name,
                &mut current_version,
                &mut current_source,
                &mut current_checksum,
            );
            in_package = true;
            continue;
        }
        if line.starts_with('[') {
            flush_package(
                &mut packages,
                &mut current_name,
                &mut current_version,
                &mut current_source,
                &mut current_checksum,
            );
            in_package = false;
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(val) = parse_toml_string_field(line, "name") {
            current_name = Some(val);
        } else if let Some(val) = parse_toml_string_field(line, "version") {
            current_version = Some(val);
        } else if let Some(val) = parse_toml_string_field(line, "source") {
            current_source = Some(val);
        } else if let Some(val) = parse_toml_string_field(line, "checksum") {
            current_checksum = Some(val);
        }
    }

    flush_package(
        &mut packages,
        &mut current_name,
        &mut current_version,
        &mut current_source,
        &mut current_checksum,
    );

    if packages.is_empty() {
        return Err(ToolError::InvalidArgument(String::from(
            "Cargo.lock contained no [[package]] entries",
        )));
    }

    packages.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.version.cmp(&b.version)));
    Ok(packages)
}

/// Generate a `CycloneDX` 1.5 [`SbomDocument`] from a `Cargo.lock` file path.
///
/// # Errors
/// Returns [`ToolError::Io`] or [`ToolError::InvalidArgument`] if the lockfile cannot be read or parsed.
pub fn generate_sbom_from_lockfile(
    lockfile_path: &Path,
    root_version: &str,
) -> Result<SbomDocument, ToolError> {
    let lock_text = fs::read_to_string(lockfile_path)?;
    let components = parse_cargo_lock(&lock_text)?;
    Ok(SbomDocument {
        root_name: String::from("alestia"),
        root_version: root_version.to_owned(),
        root_license: String::from("GPL-2.0-or-later"),
        components,
    })
}

fn flush_package(
    out: &mut Vec<LockPackage>,
    name: &mut Option<String>,
    version: &mut Option<String>,
    source: &mut Option<String>,
    checksum: &mut Option<String>,
) {
    if let (Some(n), Some(v)) = (name.take(), version.take()) {
        out.push(LockPackage {
            name: n,
            version: v,
            source: source.take(),
            checksum: checksum.take(),
        });
    } else {
        *name = None;
        *version = None;
        *source = None;
        *checksum = None;
    }
}

fn parse_toml_string_field(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let val = rest.strip_prefix('=')?.trim();
    let unquoted = val.strip_prefix('"')?.strip_suffix('"')?;
    Some(unquoted.to_owned())
}

fn escape_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}
