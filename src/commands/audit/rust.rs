//! Rust backend and workspace audit checks.

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::{AuditFinding, AuditSeverity, rel_str};

pub(super) fn audit_rust(project_root: &Path, rust_root: &Path, findings: &mut Vec<AuditFinding>) {
    let root_cargo_path = project_root.join("Cargo.toml");
    let root_cargo = fs::read_to_string(&root_cargo_path).unwrap_or_default();

    let member_dirs = resolve_cargo_workspace_members(project_root, rust_root, &root_cargo);
    let workspace_has_2024 = root_cargo
        .parse::<toml::Value>()
        .ok()
        .and_then(|v| {
            v.get("workspace")?
                .get("package")?
                .get("edition")?
                .as_str()
                .map(|s| s == "2024")
        })
        .unwrap_or(false);

    let mut combined = root_cargo;
    let edition_re = Regex::new(r#"edition\s*=\s*"2024""#).ok();
    let edition_ws_re = Regex::new(r"edition\.workspace\s*=\s*true").ok();

    for member_dir in &member_dirs {
        let member_cargo_path = member_dir.join("Cargo.toml");
        let member_cargo = fs::read_to_string(&member_cargo_path).unwrap_or_default();
        combined.push('\n');
        combined.push_str(&member_cargo);

        let has_edition_2024 = edition_re
            .as_ref()
            .is_some_and(|re| re.is_match(&member_cargo))
            || (workspace_has_2024
                && edition_ws_re
                    .as_ref()
                    .is_some_and(|re| re.is_match(&member_cargo)));
        if !has_edition_2024 {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "rust".to_owned(),
                message: r#"Rust crate should use the latest stable edition (`edition = "2024"`)."#
                    .to_owned(),
                file: Some(rel_str(project_root, &member_cargo_path)),
            });
        }
    }

    if let Ok(re) = Regex::new(r#"mod_module_files\s*=\s*"deny""#)
        && !re.is_match(&combined)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "rust".to_owned(),
            message: r#"Configure `mod_module_files = "deny"` under `[lints.clippy]` (or `[workspace.lints.clippy]`) to prefer named module files."#.to_owned(),
            file: Some(rel_str(project_root, &root_cargo_path)),
        });
    }
    if !project_root.join("rust-toolchain.toml").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "rust".to_owned(),
            message: "Missing rust-toolchain.toml.".to_owned(),
            file: None,
        });
    }
    if !project_root.join("deny.toml").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Hygiene,
            category: "rust".to_owned(),
            message: "Missing deny.toml for cargo-deny supply-chain checks.".to_owned(),
            file: None,
        });
    }
}

fn resolve_cargo_workspace_members(
    project_root: &Path,
    rust_root: &Path,
    root_cargo: &str,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(parsed) = root_cargo.parse::<toml::Value>()
        && let Some(members) = parsed
            .get("workspace")
            .and_then(|w| w.get("members"))
            .and_then(toml::Value::as_array)
    {
        for entry in members.iter().filter_map(toml::Value::as_str) {
            if let Some(prefix) = entry.strip_suffix("/*") {
                let parent = project_root.join(prefix);
                if let Ok(read_dir) = fs::read_dir(&parent) {
                    let mut matched: Vec<PathBuf> = read_dir
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_dir() && p.join("Cargo.toml").is_file())
                        .collect();
                    matched.sort();
                    for m in matched {
                        if !dirs.contains(&m) {
                            dirs.push(m);
                        }
                    }
                }
            } else {
                let candidate = project_root.join(entry);
                if candidate.join("Cargo.toml").is_file() && !dirs.contains(&candidate) {
                    dirs.push(candidate);
                }
            }
        }
    }
    if dirs.is_empty() && rust_root.join("Cargo.toml").is_file() {
        dirs.push(rust_root.to_path_buf());
    }
    dirs
}
