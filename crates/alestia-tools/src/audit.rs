//! Workspace safety, lint-policy, and license compliance auditor (`US-S12-04`, `NFR-003`, `NFR-010`).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::ToolError;

/// Tier-1 pure domain/parser crate entrypoints required to declare `#![forbid(unsafe_code)]` on line 1.
pub const TIER1_ENTRYPOINTS: &[&str] = &[
    "crates/alestia-util/src/lib.rs",
    "crates/alestia-math/src/lib.rs",
    "crates/alestia-astro/src/lib.rs",
    "crates/alestia-model/src/lib.rs",
    "crates/alestia-image/src/lib.rs",
    "crates/alestia-font/src/lib.rs",
    "crates/alestia-engine/src/lib.rs",
    "crates/alestia-core/src/lib.rs",
    "crates/alestia-tools/src/lib.rs",
    "crates/alestia-tools/src/main.rs",
];

/// Tier-2 hardware/scripting/UI/WASM crate entrypoints required to declare `#![deny(unsafe_code)]` on line 1.
pub const TIER2_ENTRYPOINTS: &[&str] = &[
    "crates/alestia-ephem/src/lib.rs",
    "crates/alestia-render/src/lib.rs",
    "crates/alestia-script/src/lib.rs",
    "crates/alestia-app/src/lib.rs",
    "crates/alestia-app/src/main.rs",
    "crates/alestia-web/src/lib.rs",
];

/// Single policy or safety violation discovered by [`audit_workspace`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditFinding {
    /// Policy category (`unsafe-policy`, `panic-free`, `lint-policy`, `license-policy`).
    pub category: &'static str,
    /// Relative path inside the workspace.
    pub path: String,
    /// Human-readable description of the finding.
    pub message: String,
}

/// Aggregated result of [`audit_workspace`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceAuditReport {
    /// Number of Tier-1 crate entrypoints checked.
    pub tier1_entrypoints_checked: usize,
    /// Number of Tier-2 crate entrypoints checked.
    pub tier2_entrypoints_checked: usize,
    /// Number of production Rust source files scanned under `crates/*/src/`.
    pub files_scanned: usize,
    /// Number of packages recorded in `Cargo.lock`.
    pub lockfile_packages: usize,
    /// Count of `unsafe` policy violations.
    pub unsafe_violations: usize,
    /// Count of disallowed `.unwrap()` / `.expect(` / `panic!(` occurrences in non-test code.
    pub panic_or_unwrap_hits: usize,
    /// Count of bare `#[allow(` attributes in non-test code.
    pub allow_attribute_hits: usize,
    /// Whether `deny.toml` license/source policies match Alestia's `GPL-2.0-or-later` gate.
    pub license_policy_ok: bool,
    /// Detailed findings (empty when clean).
    pub findings: Vec<AuditFinding>,
}

impl WorkspaceAuditReport {
    /// Return `true` when zero findings were recorded and `deny.toml` passed.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty() && self.license_policy_ok
    }

    /// Render a human-readable audit summary.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "Alestia Security & Policy Audit (NFR-003 / NFR-010)");
        let _ = writeln!(
            out,
            "  Tier-1 forbid(unsafe_code) checked: {}",
            self.tier1_entrypoints_checked
        );
        let _ = writeln!(
            out,
            "  Tier-2 deny(unsafe_code) checked:   {}",
            self.tier2_entrypoints_checked
        );
        let _ = writeln!(
            out,
            "  Production .rs files scanned:       {}",
            self.files_scanned
        );
        let _ = writeln!(
            out,
            "  Cargo.lock packages indexed:        {}",
            self.lockfile_packages
        );
        let _ = writeln!(
            out,
            "  Unsafe / panic / allow hits:        {} / {} / {}",
            self.unsafe_violations, self.panic_or_unwrap_hits, self.allow_attribute_hits
        );
        let _ = writeln!(
            out,
            "  deny.toml GPL-2.0-or-later policy:  {}",
            if self.license_policy_ok {
                "PASS"
            } else {
                "FAIL"
            }
        );
        for f in &self.findings {
            let _ = writeln!(out, "  [FINDING][{}] {}: {}", f.category, f.path, f.message);
        }
        let _ = write!(
            out,
            "  Overall status:                     {}",
            if self.is_clean() { "PASS" } else { "FAIL" }
        );
        out
    }

    /// Serialize the audit report as deterministic JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut findings_json = String::from("[");
        for (i, f) in self.findings.iter().enumerate() {
            if i > 0 {
                findings_json.push(',');
            }
            let _ = write!(
                findings_json,
                "{{\"category\":\"{}\",\"path\":\"{}\",\"message\":\"{}\"}}",
                escape_json(f.category),
                escape_json(&f.path),
                escape_json(&f.message)
            );
        }
        findings_json.push(']');

        format!(
            "{{\n\
             \x20 \"tier1_entrypoints_checked\": {},\n\
             \x20 \"tier2_entrypoints_checked\": {},\n\
             \x20 \"files_scanned\": {},\n\
             \x20 \"lockfile_packages\": {},\n\
             \x20 \"unsafe_violations\": {},\n\
             \x20 \"panic_or_unwrap_hits\": {},\n\
             \x20 \"allow_attribute_hits\": {},\n\
             \x20 \"license_policy_ok\": {},\n\
             \x20 \"clean\": {},\n\
             \x20 \"findings\": {findings_json}\n\
             }}",
            self.tier1_entrypoints_checked,
            self.tier2_entrypoints_checked,
            self.files_scanned,
            self.lockfile_packages,
            self.unsafe_violations,
            self.panic_or_unwrap_hits,
            self.allow_attribute_hits,
            self.license_policy_ok,
            self.is_clean(),
        )
    }
}

/// Audit an Alestia workspace directory against `NFR-003` (memory safety), lint rules, and `deny.toml`.
///
/// # Errors
/// Returns [`ToolError::Io`] or [`ToolError::InvalidArgument`] if the workspace root is unreadable.
pub fn audit_workspace(workspace_root: &Path) -> Result<WorkspaceAuditReport, ToolError> {
    if !workspace_root.join("Cargo.toml").is_file() {
        return Err(ToolError::InvalidArgument(format!(
            "{} does not contain a workspace Cargo.toml",
            workspace_root.display()
        )));
    }

    let mut findings = Vec::new();
    let mut unsafe_violations = 0_usize;
    let mut panic_or_unwrap_hits = 0_usize;
    let mut allow_attribute_hits = 0_usize;

    for rel in TIER1_ENTRYPOINTS {
        let full = workspace_root.join(rel);
        let content = fs::read_to_string(&full)?;
        let first_line = content.lines().next().unwrap_or("").trim();
        if first_line != "#![forbid(unsafe_code)]" {
            unsafe_violations += 1;
            findings.push(AuditFinding {
                category: "unsafe-policy",
                path: (*rel).to_owned(),
                message: format!(
                    "expected '#![forbid(unsafe_code)]' on line 1, found '{first_line}'"
                ),
            });
        }
    }

    for rel in TIER2_ENTRYPOINTS {
        let full = workspace_root.join(rel);
        let content = fs::read_to_string(&full)?;
        let first_line = content.lines().next().unwrap_or("").trim();
        if first_line != "#![deny(unsafe_code)]" && first_line != "#![forbid(unsafe_code)]" {
            unsafe_violations += 1;
            findings.push(AuditFinding {
                category: "unsafe-policy",
                path: (*rel).to_owned(),
                message: format!(
                    "expected '#![deny(unsafe_code)]' on line 1, found '{first_line}'"
                ),
            });
        }
    }

    let mut rs_files = Vec::new();
    collect_crate_src_files(&workspace_root.join("crates"), &mut rs_files)?;
    rs_files.sort();

    for path in &rs_files {
        let content = fs::read_to_string(path)?;
        let rel = path
            .strip_prefix(workspace_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        scan_production_source(
            &rel,
            &content,
            &mut unsafe_violations,
            &mut panic_or_unwrap_hits,
            &mut allow_attribute_hits,
            &mut findings,
        );
    }

    let deny_path = workspace_root.join("deny.toml");
    let license_policy_ok = if let Ok(deny_text) = fs::read_to_string(&deny_path) {
        let has_gpl = deny_text.contains("\"GPL-2.0-or-later\"");
        let denies_unknown_reg = deny_text.contains("unknown-registry = \"deny\"");
        let denies_wildcards = deny_text.contains("wildcards = \"deny\"");
        if !(has_gpl && denies_unknown_reg && denies_wildcards) {
            findings.push(AuditFinding {
                category: "license-policy",
                path: String::from("deny.toml"),
                message: String::from(
                    "deny.toml missing required GPL-2.0-or-later / unknown-registry / wildcards gates",
                ),
            });
        }
        has_gpl && denies_unknown_reg && denies_wildcards
    } else {
        findings.push(AuditFinding {
            category: "license-policy",
            path: String::from("deny.toml"),
            message: String::from("deny.toml not found at workspace root"),
        });
        false
    };

    let lockfile_packages = fs::read_to_string(workspace_root.join("Cargo.lock"))
        .map_or(0, |txt| {
            txt.lines().filter(|l| l.trim() == "[[package]]").count()
        });

    Ok(WorkspaceAuditReport {
        tier1_entrypoints_checked: TIER1_ENTRYPOINTS.len(),
        tier2_entrypoints_checked: TIER2_ENTRYPOINTS.len(),
        files_scanned: rs_files.len(),
        lockfile_packages,
        unsafe_violations,
        panic_or_unwrap_hits,
        allow_attribute_hits,
        license_policy_ok,
        findings,
    })
}

fn collect_crate_src_files(crates_dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ToolError> {
    if !crates_dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(crates_dir)? {
        let entry = entry?;
        let src_dir = entry.path().join("src");
        if src_dir.is_dir() {
            collect_rs_recursive(&src_dir, out)?;
        }
    }
    Ok(())
}

fn collect_rs_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ToolError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_recursive(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn scan_production_source(
    rel: &str,
    content: &str,
    unsafe_violations: &mut usize,
    panic_or_unwrap_hits: &mut usize,
    allow_attribute_hits: &mut usize,
    findings: &mut Vec<AuditFinding>,
) {
    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed == "#[cfg(test)]" {
            break;
        }
        let code = strip_comments_and_strings(trimmed);
        let line_no = idx + 1;

        if code.contains("unsafe {") || code.contains("unsafe fn ") || code.contains("unsafe impl ")
        {
            *unsafe_violations += 1;
            findings.push(AuditFinding {
                category: "unsafe-policy",
                path: format!("{rel}:{line_no}"),
                message: String::from("manual unsafe construct found in production source"),
            });
        }
        if code.contains(".unwrap()") || code.contains(".expect(") || code.contains("panic!(") {
            *panic_or_unwrap_hits += 1;
            findings.push(AuditFinding {
                category: "panic-free",
                path: format!("{rel}:{line_no}"),
                message: String::from("disallowed unwrap/expect/panic in production source"),
            });
        }
        if code.contains("#[allow(") || code.contains("#![allow(") {
            *allow_attribute_hits += 1;
            findings.push(AuditFinding {
                category: "lint-policy",
                path: format!("{rel}:{line_no}"),
                message: String::from(
                    "bare #[allow(...)] attribute found (use #[expect(..., reason = ...)])",
                ),
            });
        }
    }
}

fn strip_comments_and_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut in_str = false;
    let mut escaped = false;

    while let Some(ch) = chars.next() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if ch == '"' {
            in_str = true;
            continue;
        }
        out.push(ch);
    }
    out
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
