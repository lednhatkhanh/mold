//! Rust backend and workspace audit checks.

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::{AuditFinding, AuditSeverity, rel_str, walk_files};

pub(super) fn audit_rust(project_root: &Path, rust_root: &Path, findings: &mut Vec<AuditFinding>) {
    let root_cargo_path = project_root.join("Cargo.toml");
    let root_cargo = fs::read_to_string(&root_cargo_path).unwrap_or_default();

    let member_dirs = resolve_cargo_workspace_members(project_root, rust_root, &root_cargo);
    let parsed_root: Option<toml::Table> = toml::from_str(&root_cargo).ok();
    let is_workspace = parsed_root
        .as_ref()
        .is_some_and(|v| v.get("workspace").is_some());
    let workspace_has_2024 = parsed_root
        .as_ref()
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
    let lints_ws_re = Regex::new(
        r"(?m)(^\s*\[lints\]\s*\n\s*workspace\s*=\s*true|^\s*lints\.workspace\s*=\s*true)",
    )
    .ok();
    let member_lints_re = Regex::new(r"(?m)^\s*\[lints\.(rust|clippy)\]").ok();
    let unsafe_forbid_re = Regex::new(r#"unsafe_code\s*=\s*"forbid""#).ok();
    let unsafe_deny_re = Regex::new(r#"unsafe_code\s*=\s*"deny""#).ok();
    let unsafe_op_in_fn_re = Regex::new(
        r#"unsafe_op_in_unsafe_fn\s*=\s*(?:"(?:deny|forbid)"|\{[^}]*level\s*=\s*"(?:deny|forbid)")"#,
    )
    .ok();
    let undoc_unsafe_re = Regex::new(
        r#"undocumented_unsafe_blocks\s*=\s*(?:"(?:deny|forbid)"|\{[^}]*level\s*=\s*"(?:deny|forbid)")"#,
    )
    .ok();
    let multi_unsafe_re = Regex::new(
        r#"multiple_unsafe_ops_per_block\s*=\s*(?:"(?:deny|forbid)"|\{[^}]*level\s*=\s*"(?:deny|forbid)")"#,
    )
    .ok();
    let mut has_relaxed_unsafe = false;

    for member_dir in &member_dirs {
        let member_cargo_path = member_dir.join("Cargo.toml");
        let member_cargo = fs::read_to_string(&member_cargo_path).unwrap_or_default();
        combined.push('\n');
        combined.push_str(&member_cargo);

        if is_workspace
            && member_cargo_path != root_cargo_path
            && !lints_ws_re
                .as_ref()
                .is_some_and(|re| re.is_match(&member_cargo))
            && !member_lints_re
                .as_ref()
                .is_some_and(|re| re.is_match(&member_cargo))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "rust".to_owned(),
                message: "Workspace member crate does not inherit workspace lints (`[lints] workspace = true`) or declare `[lints.rust]` / `[lints.clippy]`.".to_owned(),
                file: Some(rel_str(project_root, &member_cargo_path)),
            });
        }

        if unsafe_deny_re
            .as_ref()
            .is_some_and(|re| re.is_match(&member_cargo))
        {
            has_relaxed_unsafe = true;
            audit_unsafe_safety_comments(project_root, member_dir, findings);
        }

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

    let has_unsafe_forbid = unsafe_forbid_re
        .as_ref()
        .is_some_and(|re| re.is_match(&combined));
    let has_unsafe_deny = unsafe_deny_re
        .as_ref()
        .is_some_and(|re| re.is_match(&combined));
    if !has_unsafe_forbid && !has_unsafe_deny {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "rust".to_owned(),
            message: r#"Configure `unsafe_code = "forbid"` (or `"deny"` when justified for FFI) under `[lints.rust]` / `[workspace.lints.rust]`."#.to_owned(),
            file: Some(rel_str(project_root, &root_cargo_path)),
        });
    } else {
        let mut missing_unsafe_lints = Vec::new();
        if !unsafe_op_in_fn_re
            .as_ref()
            .is_some_and(|re| re.is_match(&combined))
        {
            missing_unsafe_lints.push("unsafe_op_in_unsafe_fn");
        }
        if !undoc_unsafe_re
            .as_ref()
            .is_some_and(|re| re.is_match(&combined))
        {
            missing_unsafe_lints.push("undocumented_unsafe_blocks");
        }
        if !multi_unsafe_re
            .as_ref()
            .is_some_and(|re| re.is_match(&combined))
        {
            missing_unsafe_lints.push("multiple_unsafe_ops_per_block");
        }
        if !missing_unsafe_lints.is_empty() {
            let missing_str = missing_unsafe_lints.join(", ");
            if has_relaxed_unsafe || !has_unsafe_forbid {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "rust".to_owned(),
                    message: format!(
                        r#"Because `unsafe_code` is relaxed from `"forbid"`, configure companion Rust/Clippy unsafe guardrails (`{missing_str} = "deny"`) under `[lints.*]` / `[workspace.lints.*]`."#
                    ),
                    file: Some(rel_str(project_root, &root_cargo_path)),
                });
            } else {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Hygiene,
                    category: "rust".to_owned(),
                    message: format!(
                        r#"Configure defense-in-depth Rust/Clippy unsafe guardrails alongside `unsafe_code = "forbid"` (missing: `{missing_str} = "deny"`) under `[lints.*]` / `[workspace.lints.*]`."#
                    ),
                    file: Some(rel_str(project_root, &root_cargo_path)),
                });
            }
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

fn audit_unsafe_safety_comments(
    project_root: &Path,
    crate_dir: &Path,
    findings: &mut Vec<AuditFinding>,
) {
    let src_dir = crate_dir.join("src");
    if !src_dir.is_dir() {
        return;
    }
    let (Ok(unsafe_block_re), Ok(safety_re)) = (
        Regex::new(r"\bunsafe\s*\{"),
        Regex::new(r"(?i)//\s*safety:"),
    ) else {
        return;
    };

    for file in walk_files(&src_dir) {
        if file.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let lines: Vec<&str> = content.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || !unsafe_block_re.is_match(trimmed) {
                continue;
            }
            let code_before_comment = trimmed.split("//").next().unwrap_or(trimmed);
            if !unsafe_block_re.is_match(code_before_comment) {
                continue;
            }
            let has_safety = lines[..idx]
                .iter()
                .rev()
                .take_while(|prev| {
                    let t = prev.trim();
                    t.is_empty() || t.starts_with("//")
                })
                .any(|prev| safety_re.is_match(prev));
            if !has_safety {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "rust".to_owned(),
                    message: format!(
                        "`unsafe` block at line {} is missing a preceding `// SAFETY:` comment explaining the upheld invariant.",
                        idx + 1
                    ),
                    file: Some(rel_str(project_root, &file)),
                });
            }
        }
    }
}

fn resolve_cargo_workspace_members(
    project_root: &Path,
    rust_root: &Path,
    root_cargo: &str,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(parsed) = toml::from_str::<toml::Table>(root_cargo)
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
