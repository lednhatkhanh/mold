//! Stack-auto-detecting repository auditor (`mold audit`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cli::AuditArgs;
use crate::commands::check_skills::scan_skills;

/// Antigravity's exact per-file rule cap (`24,000` bytes).
const AGENTS_MD_MAX_BYTES: usize = 24_000;

/// Audit finding severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    /// Must be fixed (security, boundary, or compatibility bug).
    Critical,
    /// Strongly recommended Mold v2.2 standard.
    Recommended,
    /// Cleanliness / hygiene improvement.
    Hygiene,
}

/// A single audit finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditFinding {
    /// Finding severity.
    pub severity: AuditSeverity,
    /// Finding category (e.g. `skills`, `monorepo`, `rust`, `terraform`).
    pub category: String,
    /// Human-readable description and remediation guidance.
    pub message: String,
    /// Optional workspace-relative file path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// Counts grouped by severity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditCounts {
    /// Critical findings count.
    pub critical: usize,
    /// Recommended findings count.
    pub recommended: usize,
    /// Hygiene findings count.
    pub hygiene: usize,
}

/// Complete audit report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    /// Canonical project root path.
    pub project_root: String,
    /// Summary counts by severity.
    pub counts: AuditCounts,
    /// Detailed findings.
    pub findings: Vec<AuditFinding>,
}

const BANNED_DEPENDENCIES: &[(&str, &str)] = &[
    ("lodash", "Use native modern JS/TS or es-toolkit."),
    ("lodash-es", "Use native modern JS/TS or es-toolkit."),
    ("moment", "Use native ES2026 Temporal."),
    ("date-fns", "Use native ES2026 Temporal."),
    ("dayjs", "Use native ES2026 Temporal."),
    ("clsx", "Use cn from #/lib/cn.ts."),
    ("tailwind-merge", "Use cn from #/lib/cn.ts."),
    ("classnames", "Use cn from #/lib/cn.ts."),
    (
        "react-hook-form",
        "Use @tanstack/react-form or React Aria <Form> + useActionState.",
    ),
    ("formik", "Use @tanstack/react-form."),
    (
        "@t3-oss/env-nextjs",
        "Validate env vars directly with Zod 4 in src/env/{server,client}.ts.",
    ),
    (
        "usehooks-ts",
        "Use foxact re-exported through src/lib/hooks/index.ts.",
    ),
    (
        "react-use",
        "Use foxact re-exported through src/lib/hooks/index.ts.",
    ),
    (
        "@uidotdev/usehooks",
        "Use foxact re-exported through src/lib/hooks/index.ts.",
    ),
    (
        "zustand",
        "Follow the Mold state hierarchy (RSC, nuqs, TanStack Query, opt-in Jotai).",
    ),
    ("redux", "Follow the Mold state hierarchy."),
    ("@reduxjs/toolkit", "Follow the Mold state hierarchy."),
];

const BANNED_PREFIXES: &[&str] = &["@radix-ui/", "@base-ui/", "@headlessui/", "@hookform/"];

const REQUIRED_TS_FLAGS: &[&str] = &[
    "strict",
    "noUncheckedIndexedAccess",
    "exactOptionalPropertyTypes",
    "verbatimModuleSyntax",
    "erasableSyntaxOnly",
    "noImplicitOverride",
    "noImplicitReturns",
    "noFallthroughCasesInSwitch",
    "noPropertyAccessFromIndexSignature",
    "useUnknownInCatchVariables",
    "isolatedModules",
    "noUncheckedSideEffectImports",
];

const IGNORE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".next",
    "out",
    "dist",
    "coverage",
    ".turbo",
    ".moon",
    ".agents",
    "target",
    ".terraform",
];

const NON_ANTIGRAVITY_PATHS: &[&str] = &[
    "CLAUDE.md",
    ".claude",
    ".cursor",
    ".cursorrules",
    ".codex",
    ".windsurfrules",
    ".github/copilot-instructions.md",
];

/// Runs `mold audit`.
///
/// # Errors
///
/// Returns an error if serialization fails.
pub fn run(args: &AuditArgs) -> Result<()> {
    let report = audit_project(&args.project);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", format_markdown(&report));
    }
    Ok(())
}

/// Audits `project_path` across all auto-detected stacks.
#[must_use]
pub fn audit_project(project_path: &Path) -> AuditReport {
    let project_root =
        fs::canonicalize(project_path).unwrap_or_else(|_| project_path.to_path_buf());
    let mut findings: Vec<AuditFinding> = Vec::new();

    // 1. Antigravity skill hygiene
    let skills = scan_skills(Some(&project_root), false);
    for overlap in skills.project_overlaps_global {
        let origins = overlap
            .global_locations
            .iter()
            .map(|l| l.origin.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        findings.push(AuditFinding {
            severity: AuditSeverity::Hygiene,
            category: "skills".to_owned(),
            message: format!(
                "Project skill \"{}\" duplicates global skill ({origins}). Remove from .agents/skills/.",
                overlap.name
            ),
            file: Some(rel_str(&project_root, Path::new(&overlap.project_path))),
        });
    }
    for dup in skills.global_duplicates {
        let locs = dup
            .locations
            .iter()
            .map(|l| l.path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        findings.push(AuditFinding {
            severity: AuditSeverity::Hygiene,
            category: "skills".to_owned(),
            message: format!(
                "Global skill \"{}\" is installed in multiple locations ({locs}).",
                dup.name
            ),
            file: None,
        });
    }

    // 1a. Antigravity-only hygiene: flag stray non-Antigravity agent files
    for stray in NON_ANTIGRAVITY_PATHS {
        if project_root.join(stray).exists() {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "harness".to_owned(),
                message: format!(
                    "Non-Antigravity agent artifact `{stray}` detected. Mold v2.2 is Antigravity-only; remove unless intentionally needed."
                ),
                file: Some((*stray).to_owned()),
            });
        }
    }

    // Auto-detect active stacks
    let has_js = project_root.join("package.json").is_file()
        || project_root.join("apps/web/package.json").is_file();
    let has_moon = project_root.join(".moon/workspace.yml").is_file();
    let has_legacy_turbo =
        project_root.join("turbo.json").is_file() || project_root.join("turbo.jsonc").is_file();
    let rust_root = if project_root.join("services/api/Cargo.toml").is_file() {
        Some(project_root.join("services/api"))
    } else if project_root.join("Cargo.toml").is_file() {
        Some(project_root.clone())
    } else {
        None
    };
    let tf_roots = discover_terraform_roots(&project_root);

    // 1b. Legacy Turborepo migration check
    if has_legacy_turbo {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "monorepo".to_owned(),
            message: "Legacy turbo.json detected. Mold standardizes monorepos on Moon (moonrepo.dev). Migrate with `pnpm add -D -w @moonrepo/cli && pnpm exec moon init && pnpm exec moon extension add migrate-turborepo && pnpm exec moon ext migrate-turborepo -- --cleanup` (or install `moon` via `proto`).".to_owned(),
            file: Some("turbo.json".to_owned()),
        });
    } else {
        audit_stale_turbo_refs(&project_root, &mut findings);
    }

    // 1b2. Legacy Turborepo skills & Moon debug-task skill check
    for proj_skill in &skills.project_skills {
        if proj_skill.name == "turborepo" {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: "Legacy Turborepo skill detected. Remove `.agents/skills/turborepo` after migrating to Moon.".to_owned(),
                file: Some(rel_str(&project_root, Path::new(&proj_skill.path))),
            });
        } else if proj_skill.name == "add" {
            let skill_md = Path::new(&proj_skill.path).join("SKILL.md");
            if fs::read_to_string(&skill_md).is_ok_and(|c| {
                let lower = c.to_ascii_lowercase();
                lower.contains("turbo") || lower.contains("skills add")
            }) {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Hygiene,
                    category: "skills".to_owned(),
                    message: "Legacy v1.x `add` skill detected. Remove `.agents/skills/add` unless intentionally maintained.".to_owned(),
                    file: Some(rel_str(&project_root, Path::new(&proj_skill.path))),
                });
            }
        }
    }

    if has_moon {
        let has_debug_task = skills.global_skills.iter().any(|s| s.name == "debug-task")
            || skills.project_skills.iter().any(|s| s.name == "debug-task");
        if !has_debug_task {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "skills".to_owned(),
                message: "Moon workspace is missing the `debug-task` skill. Install with `pnpm dlx skills add moonrepo/moon --skill debug-task -a antigravity -p -y`.".to_owned(),
                file: None,
            });
        }
    }

    // 1c. Moon checks
    if has_moon {
        audit_moon(&project_root, &mut findings);
    }

    // 1d. Universal Antigravity harness checks
    let agents_md = project_root.join("AGENTS.md");
    if !agents_md.is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "harness".to_owned(),
            message: "Missing AGENTS.md.".to_owned(),
            file: None,
        });
    } else if let Ok(content) = fs::read_to_string(&agents_md) {
        let bytes = content.len();
        if bytes > AGENTS_MD_MAX_BYTES {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "harness".to_owned(),
                message: format!(
                    "AGENTS.md is {bytes} bytes (exceeds Antigravity's {AGENTS_MD_MAX_BYTES}-byte per-file rule cap)."
                ),
                file: Some("AGENTS.md".to_owned()),
            });
        }
    }

    audit_hooks(&project_root, &mut findings);

    // 2. Next.js / TypeScript checks
    if has_js {
        audit_nextjs(&project_root, &mut findings);
    }

    // 3. Rust backend checks
    if let Some(r_root) = rust_root {
        audit_rust(&project_root, &r_root, &mut findings);
    }

    // 4. GCP Terraform checks
    for t_root in &tf_roots {
        audit_terraform(&project_root, t_root, &mut findings);
    }

    let counts = AuditCounts {
        critical: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Critical)
            .count(),
        recommended: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Recommended)
            .count(),
        hygiene: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Hygiene)
            .count(),
    };

    AuditReport {
        project_root: project_root.display().to_string(),
        counts,
        findings,
    }
}

/// Discovers Terraform root directories (`infra/gcp`, `infra/*`, `terraform`, or `.`).
#[must_use]
pub(crate) fn discover_terraform_roots(project_root: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let candidates = [
        project_root.join("infra/gcp"),
        project_root.join("terraform"),
    ];
    for dir in candidates {
        if (dir.join("terraform.tf").is_file() || dir.join("main.tf").is_file())
            && !roots.contains(&dir)
        {
            roots.push(dir);
        }
    }
    let infra_dir = project_root.join("infra");
    if let Ok(entries) = fs::read_dir(&infra_dir) {
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("terraform.tf").is_file())
            .collect();
        subdirs.sort();
        for dir in subdirs {
            if !roots.contains(&dir) {
                roots.push(dir);
            }
        }
    }
    if project_root.join("terraform.tf").is_file() && !roots.contains(&project_root.to_path_buf()) {
        roots.push(project_root.to_path_buf());
    }
    roots
}

fn audit_hooks(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    let hooks_json = project_root.join(".agents/hooks.json");
    match fs::read_to_string(&hooks_json) {
        Err(_) => findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "harness".to_owned(),
            message: "Missing .agents/hooks.json. Run `mold upgrade` to install native Rust hooks."
                .to_owned(),
            file: None,
        }),
        Ok(raw) => {
            if raw.contains("hooks/post-edit")
                || raw.contains("hooks/on-stop")
                || raw.contains("node ./hooks/")
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "harness".to_owned(),
                    message: "Legacy Node.js hook commands detected in .agents/hooks.json. Migrate to native Rust hooks (`mold hook post-edit` / `mold hook on-stop`) via `mold upgrade --cleanup-legacy`.".to_owned(),
                    file: Some(".agents/hooks.json".to_owned()),
                });
            } else if !raw.contains("mold hook post-edit") || !raw.contains("mold hook on-stop") {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "harness".to_owned(),
                    message: ".agents/hooks.json does not invoke native `mold hook post-edit` and `mold hook on-stop`. Run `mold upgrade` to sync hooks.".to_owned(),
                    file: Some(".agents/hooks.json".to_owned()),
                });
            }
        }
    }

    let legacy_hooks_dir = project_root.join(".agents/hooks");
    if let Ok(entries) = fs::read_dir(&legacy_hooks_dir) {
        let mut legacy_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| matches!(e, "ts" | "js" | "mjs" | "cjs"))
            })
            .collect();
        legacy_files.sort();
        for file in legacy_files {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "harness".to_owned(),
                message: "Legacy Mold v1.x Node hook script detected. Remove it after migrating .agents/hooks.json to native `mold hook` (or run `mold upgrade --cleanup-legacy`).".to_owned(),
                file: Some(rel_str(project_root, &file)),
            });
        }
    }
}

fn audit_stale_turbo_refs(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    for rel in [
        ".gitignore",
        ".dockerignore",
        ".oxlintrc.json",
        "oxfmt.config.ts",
        "knip.json",
    ] {
        let path = project_root.join(rel);
        if let Ok(raw) = fs::read_to_string(&path)
            && (raw.contains(".turbo") || raw.contains("TURBO_"))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "monorepo".to_owned(),
                message: format!(
                    "Stale Turborepo (`.turbo` / `TURBO_`) reference left in `{rel}`. Remove it now that Turborepo is not in use."
                ),
                file: Some(rel.to_owned()),
            });
        }
    }
}

fn audit_moon(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    if !project_root.join(".moon/toolchains.yml").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "monorepo".to_owned(),
            message:
                "Moon workspace is missing .moon/toolchains.yml (plural — Moon v2+/v3 format)."
                    .to_owned(),
            file: None,
        });
    }
    if let Ok(ws_yml) = fs::read_to_string(project_root.join(".moon/workspace.yml"))
        && let Ok(re) = Regex::new(r"https?://(titon|moonrepo)\.dev/schemas")
        && re.is_match(&ws_yml)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "monorepo".to_owned(),
            message:
                "Replace deprecated remote $schema URL with local `./cache/schemas/workspace.json`."
                    .to_owned(),
            file: Some(".moon/workspace.yml".to_owned()),
        });
    }
    let dockerignore = project_root.join(".dockerignore");
    if let Ok(raw) = fs::read_to_string(&dockerignore)
        && !raw.contains(".moon/cache")
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "monorepo".to_owned(),
            message: "Add `.moon/cache` to root .dockerignore per Moon Docker guidelines."
                .to_owned(),
            file: Some(".dockerignore".to_owned()),
        });
    }
}

fn audit_nextjs(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    let app_root = if project_root.join("apps/web/package.json").is_file() {
        project_root.join("apps/web")
    } else {
        project_root.to_path_buf()
    };

    let root_pkg = read_json(&project_root.join("package.json"));
    let app_pkg = if app_root == project_root {
        root_pkg.clone()
    } else {
        read_json(&app_root.join("package.json"))
    };

    match &root_pkg {
        None => findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "toolchain".to_owned(),
            message: "Missing root package.json.".to_owned(),
            file: None,
        }),
        Some(pkg) => {
            if pkg.get("type").and_then(Value::as_str) != Some("module") {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: r#"Root package.json must set "type": "module" (ESM-only)."#
                        .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
            if !pkg
                .get("packageManager")
                .and_then(Value::as_str)
                .is_some_and(|pm| pm.starts_with("pnpm@12."))
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: r#"Root package.json should declare "packageManager": "pnpm@12.x"."#
                        .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
            let has_turbo = pkg
                .get("dependencies")
                .and_then(|d| d.get("turbo"))
                .is_some()
                || pkg
                    .get("devDependencies")
                    .and_then(|d| d.get("turbo"))
                    .is_some();
            if has_turbo {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "monorepo".to_owned(),
                    message:
                        r#"Remove legacy "turbo" dependency; Mold uses Moon (`@moonrepo/cli`)."#
                            .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
        }
    }

    if let Some(pkg) = &app_pkg {
        let app_pkg_rel = rel_str(project_root, &app_root.join("package.json"));
        if pkg
            .get("imports")
            .and_then(|i| i.get("#/*"))
            .and_then(Value::as_str)
            != Some("./src/*")
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "toolchain".to_owned(),
                message: r##"App package.json should declare "imports": { "#/*": "./src/*" }."##
                    .to_owned(),
                file: Some(app_pkg_rel.clone()),
            });
        }

        let mut all_deps: BTreeMap<String, String> = BTreeMap::new();
        for section in ["dependencies", "devDependencies"] {
            if let Some(obj) = pkg.get(section).and_then(Value::as_object) {
                for (k, v) in obj {
                    if let Some(spec) = v.as_str() {
                        all_deps.insert(k.clone(), spec.to_owned());
                    }
                }
            }
        }

        let unstable_re = Regex::new(r"^[\^~](0\.|.*-)").ok();
        for (dep, spec) in &all_deps {
            if let Some((_, msg)) = BANNED_DEPENDENCIES.iter().find(|(b, _)| b == &dep.as_str()) {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Critical,
                    category: "dependencies".to_owned(),
                    message: format!(r#"Disallowed dependency "{dep}" installed. {msg}"#),
                    file: Some(app_pkg_rel.clone()),
                });
            }
            if BANNED_PREFIXES.iter().any(|prefix| dep.starts_with(prefix)) {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Critical,
                    category: "dependencies".to_owned(),
                    message: format!(r#"Disallowed dependency "{dep}" installed (banned prefix)."#),
                    file: Some(app_pkg_rel.clone()),
                });
            }
            if spec != "catalog:" && unstable_re.as_ref().is_some_and(|re| re.is_match(spec)) {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "dependencies".to_owned(),
                    message: format!(
                        r#"Unstable package "{dep}": "{spec}" must be exact-pinned (no ^ or ~)."#
                    ),
                    file: Some(app_pkg_rel.clone()),
                });
            }
        }
    }

    // pnpm-workspace.yaml
    let ws_yaml = project_root.join("pnpm-workspace.yaml");
    match fs::read_to_string(&ws_yaml) {
        Err(_) => findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "toolchain".to_owned(),
            message: "Missing pnpm-workspace.yaml (catalog, minimumReleaseAge, allowBuilds)."
                .to_owned(),
            file: None,
        }),
        Ok(yaml) => {
            if !yaml.contains("minimumReleaseAge:") && !yaml.contains("minimumReleaseAge :") {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: "pnpm-workspace.yaml is missing minimumReleaseAge supply-chain guard."
                        .to_owned(),
                    file: Some("pnpm-workspace.yaml".to_owned()),
                });
            }
            if let Ok(re) = Regex::new(r"skills:\s*\n\s*dirs:\s*\n\s*-\s+")
                && re.is_match(&yaml)
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Hygiene,
                    category: "toolchain".to_owned(),
                    message: "Remove non-empty skills.dirs from project pnpm-workspace.yaml (pnpm 12 requires skills.dirs in global config.yaml).".to_owned(),
                    file: Some("pnpm-workspace.yaml".to_owned()),
                });
            }
            if let Ok(cat_re) = Regex::new(
                r#"^\s*["']?([@\w/-]+)["']?\s*:\s*["']?([\^~](?:0\.\d+|[^"'\s]+-[^"'\s]+))["']?"#,
            ) {
                for line in yaml.lines() {
                    if let Some(caps) = cat_re.captures(line)
                        && let (Some(name), Some(spec)) = (caps.get(1), caps.get(2))
                    {
                        findings.push(AuditFinding {
                            severity: AuditSeverity::Recommended,
                            category: "dependencies".to_owned(),
                            message: format!(
                                r#"Catalog entry "{}": "{}" is 0.x/prerelease and must be exact-pinned."#,
                                name.as_str(),
                                spec.as_str()
                            ),
                            file: Some("pnpm-workspace.yaml".to_owned()),
                        });
                    }
                }
            }
        }
    }

    // tsconfig.json
    let tsconfig_path = app_root.join("tsconfig.json");
    let tsconfig_rel = rel_str(project_root, &tsconfig_path);
    match read_json(&tsconfig_path).and_then(|v| v.get("compilerOptions").cloned()) {
        None => findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "typescript".to_owned(),
            message: "Missing or invalid tsconfig.json.".to_owned(),
            file: Some(tsconfig_rel),
        }),
        Some(opts) => {
            if opts.get("baseUrl").is_some() {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "typescript".to_owned(),
                    message: r##"Remove "baseUrl" from tsconfig.json; use package.json "#/*" imports instead."##.to_owned(),
                    file: Some(tsconfig_rel.clone()),
                });
            }
            for flag in REQUIRED_TS_FLAGS {
                if opts.get(*flag).and_then(Value::as_bool) != Some(true) {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Recommended,
                        category: "typescript".to_owned(),
                        message: format!(r#"Missing strict TypeScript flag "{flag}: true"."#),
                        file: Some(tsconfig_rel.clone()),
                    });
                }
            }
            let has_ts_ext = opts
                .get("allowImportingTsExtensions")
                .and_then(Value::as_bool)
                == Some(true)
                || opts
                    .get("rewriteRelativeImportExtensions")
                    .and_then(Value::as_bool)
                    == Some(true);
            if !has_ts_ext {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "typescript".to_owned(),
                    message: "Enable allowImportingTsExtensions (apps) or rewriteRelativeImportExtensions (libs).".to_owned(),
                    file: Some(tsconfig_rel),
                });
            }
        }
    }

    // next.config.ts
    let next_config_path = app_root.join("next.config.ts");
    let mut has_cache_components = false;
    match fs::read_to_string(&next_config_path) {
        Err(_) => findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "nextjs".to_owned(),
            message: "Missing next.config.ts.".to_owned(),
            file: None,
        }),
        Ok(next_cfg) => {
            let next_rel = rel_str(project_root, &next_config_path);
            if let Ok(re) = Regex::new(r"reactCompiler\s*:\s*true")
                && !re.is_match(&next_cfg)
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "nextjs".to_owned(),
                    message: "next.config.ts should enable reactCompiler: true.".to_owned(),
                    file: Some(next_rel.clone()),
                });
            }
            if let Ok(re) = Regex::new(r"cacheComponents\s*:\s*true") {
                has_cache_components = re.is_match(&next_cfg);
                if !has_cache_components {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Recommended,
                        category: "nextjs".to_owned(),
                        message: "next.config.ts should enable cacheComponents: true (with partialPrefetching: true).".to_owned(),
                        file: Some(next_rel),
                    });
                }
            }
        }
    }

    if !project_root.join(".oxlintrc.json").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "lint".to_owned(),
            message: "Missing .oxlintrc.json.".to_owned(),
            file: None,
        });
    }
    if !project_root.join("oxfmt.config.ts").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "format".to_owned(),
            message: "Missing oxfmt.config.ts.".to_owned(),
            file: None,
        });
    }

    let pw_path = app_root.join("playwright.config.ts");
    if let Ok(pw_raw) = fs::read_to_string(&pw_path)
        && let (Ok(block_c), Ok(line_c), Ok(dev_re)) = (
            Regex::new(r"/\*[\s\S]*?\*/"),
            Regex::new(r"(?m)//.*$"),
            Regex::new(r"next\s+dev"),
        )
    {
        let without_blocks = block_c.replace_all(&pw_raw, "");
        let stripped = line_c.replace_all(&without_blocks, "");
        if dev_re.is_match(&stripped) {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "testing".to_owned(),
                message: "playwright.config.ts runs against `next dev`. Always run E2E against `next build && next start`.".to_owned(),
                file: Some(rel_str(project_root, &pw_path)),
            });
        }
    }

    // Source scan (src/**)
    let src_dir = app_root.join("src");
    if !src_dir.is_dir() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "architecture".to_owned(),
            message: "Missing mandatory src/ directory.".to_owned(),
            file: Some(rel_str(project_root, &app_root)),
        });
        return;
    }

    let server_only_re = Regex::new(r#"(?m)^import\s+["']server-only["'];?"#).ok();
    let feature_path_re = Regex::new(r"^features/([^/]+)/").ok();
    let cross_feature_re = Regex::new(r#"from\s+["']#/features/([^/"']+)/"#).ok();
    let double_cast_re = Regex::new(r"\bas\s+unknown\s+as\b").ok();
    let manual_memo_re = Regex::new(r"\b(useMemo|useCallback|React\.memo)\s*\(").ok();
    let memo_comment_re = Regex::new(r"(?i)//\s*memo:").ok();
    let force_dynamic_re =
        Regex::new(r#"(?m)^\s*export\s+const\s+dynamic\s*=\s*["']force-dynamic["']"#).ok();

    for file in walk_files(&src_dir) {
        let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if ext != "ts" && ext != "tsx" {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let rel = rel_str(project_root, &file);
        let rel_src = rel_str(&src_dir, &file);

        let is_server_file = (rel_src.starts_with("server/")
            || (rel_src.starts_with("features/") && rel_src.contains("/server/")))
            && !rel_src.ends_with(".test.ts")
            && !rel_src.ends_with(".test.tsx");
        if is_server_file
            && server_only_re
                .as_ref()
                .is_some_and(|re| !re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "security".to_owned(),
                message: r#"Server module is missing `import "server-only";`."#.to_owned(),
                file: Some(rel.clone()),
            });
        }

        if let Some(own_feature) = feature_path_re
            .as_ref()
            .and_then(|re| re.captures(&rel_src))
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            && let Some(re) = &cross_feature_re
        {
            for caps in re.captures_iter(&content) {
                if let Some(target_feature) = caps.get(1).map(|m| m.as_str())
                    && target_feature != own_feature
                {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Critical,
                        category: "architecture".to_owned(),
                        message: format!(
                            r#"Cross-feature deep import from feature "{own_feature}" into "{target_feature}". Move shared code to src/domain/, src/lib/, or src/components/ui/."#
                        ),
                        file: Some(rel.clone()),
                    });
                }
            }
        }

        if double_cast_re
            .as_ref()
            .is_some_and(|re| re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "typescript".to_owned(),
                message: "Double type assertion (`as unknown as`) is forbidden by Mold rules."
                    .to_owned(),
                file: Some(rel.clone()),
            });
        }

        if manual_memo_re
            .as_ref()
            .is_some_and(|re| re.is_match(&content))
            && memo_comment_re
                .as_ref()
                .is_some_and(|re| !re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "react-compiler".to_owned(),
                message: "Manual useMemo/useCallback/React.memo detected without justifying comment (`// memo: <reason>`). Let React Compiler own memoization.".to_owned(),
                file: Some(rel.clone()),
            });
        }

        if has_cache_components
            && rel_src.starts_with("app/")
            && force_dynamic_re
                .as_ref()
                .is_some_and(|re| re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "nextjs".to_owned(),
                message: r#"`export const dynamic = "force-dynamic"` is incompatible with `cacheComponents: true`. Remove it and wrap request-time reads (`cookies()`, `headers()`, `getSession()`, `searchParams`) in `<Suspense>`."#.to_owned(),
                file: Some(rel.clone()),
            });
        }

        if (rel_src == "index.ts" || rel_src.ends_with("/index.ts"))
            && rel_src != "lib/hooks/index.ts"
            && rel_src != "server/db/index.ts"
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "architecture".to_owned(),
                message: "Avoid generic index.ts barrel files (only curated facades like src/lib/hooks/index.ts are allowed).".to_owned(),
                file: Some(rel),
            });
        }
    }
}

fn audit_rust(project_root: &Path, rust_root: &Path, findings: &mut Vec<AuditFinding>) {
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

    let mut combined = root_cargo.clone();
    let edition_re = Regex::new(r#"edition\s*=\s*"2024""#).ok();
    let edition_ws_re = Regex::new(r"edition\.workspace\s*=\s*true").ok();
    let chrono_re = Regex::new(r"(?m)^\s*chrono\s*=|\[(?:workspace\.)?dependencies\.chrono\]").ok();

    if chrono_re
        .as_ref()
        .is_some_and(|re| re.is_match(&root_cargo))
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "rust".to_owned(),
            message: "Disallowed crate `chrono` detected. Use `jiff` (and `jiff-sqlx`) instead."
                .to_owned(),
            file: Some(rel_str(project_root, &root_cargo_path)),
        });
    }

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

        if member_cargo_path != root_cargo_path
            && chrono_re
                .as_ref()
                .is_some_and(|re| re.is_match(&member_cargo))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "rust".to_owned(),
                message:
                    "Disallowed crate `chrono` detected. Use `jiff` (and `jiff-sqlx`) instead."
                        .to_owned(),
                file: Some(rel_str(project_root, &member_cargo_path)),
            });
        }

        let rust_src = member_dir.join("src");
        if rust_src.is_dir() {
            for file in walk_files(&rust_src) {
                if file.file_name().and_then(|n| n.to_str()) == Some("mod.rs") {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Critical,
                        category: "rust".to_owned(),
                        message:
                            "Found `mod.rs` file. Mold enforces named module layout (`foo.rs` + `foo/bar.rs`)."
                                .to_owned(),
                        file: Some(rel_str(project_root, &file)),
                    });
                }
            }
        }
    }

    if let Ok(re) = Regex::new(r#"mod_module_files\s*=\s*"deny""#)
        && !re.is_match(&combined)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "rust".to_owned(),
            message: r#"Configure `mod_module_files = "deny"` under `[lints.clippy]` (or `[workspace.lints.clippy]`) to enforce named module files."#.to_owned(),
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

fn audit_terraform(project_root: &Path, tf_root: &Path, findings: &mut Vec<AuditFinding>) {
    let main_tf_path = tf_root.join("main.tf");
    if let Ok(main_tf) = fs::read_to_string(&main_tf_path)
        && main_tf.contains("google_project_service")
        && let Ok(re) = Regex::new(r"disable_on_destroy\s*=\s*false")
        && !re.is_match(&main_tf)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "terraform".to_owned(),
            message: "`google_project_service` must set `disable_on_destroy = false` so teardown never disables project-wide APIs.".to_owned(),
            file: Some(rel_str(project_root, &main_tf_path)),
        });
    }

    if !tf_root.join("scripts/setup.sh").is_file() || !tf_root.join("scripts/teardown.sh").is_file()
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "terraform".to_owned(),
            message:
                "Terraform GCP stack must include both `scripts/setup.sh` and `scripts/teardown.sh`."
                    .to_owned(),
            file: Some(rel_str(project_root, tf_root)),
        });
    }

    let tests_dir = tf_root.join("tests");
    let has_tf_tests = tests_dir.is_dir()
        && walk_files(&tests_dir)
            .iter()
            .any(|p| p.to_string_lossy().ends_with(".tftest.hcl"));
    if !has_tf_tests {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "terraform".to_owned(),
            message:
                "Add plan-mode `tests/*_unit_test.tftest.hcl` unit tests (with mock_provider)."
                    .to_owned(),
            file: Some(rel_str(project_root, tf_root)),
        });
    }

    for sensitive in ["terraform.tfstate", "terraform.tfvars"] {
        let sensitive_path = tf_root.join(sensitive);
        if sensitive_path.is_file() && is_file_committed_or_unignored(project_root, &sensitive_path)
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "terraform".to_owned(),
                message:
                    "Never commit terraform.tfstate or terraform.tfvars (ensure they are gitignored and commit terraform.tfvars.example instead)."
                        .to_owned(),
                file: Some(rel_str(project_root, &sensitive_path)),
            });
        }
    }
}

fn is_file_committed_or_unignored(project_root: &Path, path: &Path) -> bool {
    let rel = rel_str(project_root, path);
    if project_root.join(".git").exists() {
        let tracked = Command::new("git")
            .args(["ls-files", "--error-unmatch", &rel])
            .current_dir(project_root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if tracked {
            return true;
        }
        let ignored = Command::new("git")
            .args(["check-ignore", "-q", &rel])
            .current_dir(project_root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        return !ignored;
    }

    // Outside a Git repo, treat as safe only if root .gitignore explicitly covers the pattern.
    let gitignore = fs::read_to_string(project_root.join(".gitignore")).unwrap_or_default();
    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if filename.ends_with(".tfstate") {
        !(gitignore.contains("*.tfstate") || gitignore.contains("terraform.tfstate"))
    } else if filename.ends_with(".tfvars") {
        !(gitignore.contains("*.tfvars") || gitignore.contains("terraform.tfvars"))
    } else {
        true
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_recursive(dir, &mut out);
    out.sort();
    out
}

fn walk_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(s) = name.to_str()
            && IGNORE_DIRS.contains(&s)
        {
            continue;
        }
        let path = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                walk_recursive(&path, out);
            } else if ft.is_file() {
                out.push(path);
            }
        }
    }
}

fn rel_str(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() { ".".to_owned() } else { s }
}

fn format_markdown(report: &AuditReport) -> String {
    let mut lines = vec![
        "# Mold v2.2 Automated Audit Report".to_owned(),
        String::new(),
        format!("- **Project:** `{}`", report.project_root),
        format!(
            "- **Findings:** {} Critical · {} Recommended · {} Hygiene",
            report.counts.critical, report.counts.recommended, report.counts.hygiene
        ),
        String::new(),
    ];

    for (severity, title) in [
        (AuditSeverity::Critical, "Critical"),
        (AuditSeverity::Recommended, "Recommended"),
        (AuditSeverity::Hygiene, "Hygiene"),
    ] {
        let group: Vec<&AuditFinding> = report
            .findings
            .iter()
            .filter(|f| f.severity == severity)
            .collect();
        if group.is_empty() {
            continue;
        }
        lines.push(format!("## {title} ({})", group.len()));
        for item in group {
            let loc = item
                .file
                .as_deref()
                .map(|f| format!(" (`{f}`)"))
                .unwrap_or_default();
            lines.push(format!("- **[{}]** {}{loc}", item.category, item.message));
        }
        lines.push(String::new());
    }

    if report.findings.is_empty() {
        lines.push("All automated Mold v2.2 checks passed with zero findings.".to_owned());
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_v1_migration_remnants_and_crates_workspace_issues() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        // Moon workspace + missing debug-task + legacy turborepo skill
        fs::create_dir_all(root.join(".moon")).expect("moon dir");
        fs::write(root.join(".moon/workspace.yml"), "projects:\n  globs: []\n").expect("ws");
        fs::write(
            root.join(".moon/toolchains.yml"),
            "node:\n  version: \"26\"\n",
        )
        .expect("tc");
        fs::create_dir_all(root.join(".agents/skills/turborepo")).expect("turbo skill");
        fs::write(
            root.join(".agents/skills/turborepo/SKILL.md"),
            "---\nname: turborepo\n---\n",
        )
        .expect("turbo skill md");

        // Legacy Node hooks
        fs::create_dir_all(root.join(".agents/hooks")).expect("hooks dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"PostToolUse":[{"command":"node ./hooks/post-edit.ts"}]}"#,
        )
        .expect("hooks.json");
        fs::write(root.join(".agents/hooks/on-stop.ts"), "export {};\n").expect("on-stop");

        // Stale .turbo reference in .oxlintrc.json
        fs::write(
            root.join(".oxlintrc.json"),
            r#"{"ignorePatterns": ["**/.turbo/**"]}"#,
        )
        .expect("oxlint");

        // Multi-crate Rust workspace with mod.rs inside crates/core/src/
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.package]\nedition = \"2024\"\n[workspace.lints.clippy]\nmod_module_files = \"deny\"\n",
        )
        .expect("root cargo");
        fs::create_dir_all(root.join("crates/core/src/bad")).expect("core src");
        fs::write(
            root.join("crates/core/Cargo.toml"),
            "[package]\nname = \"core\"\nedition.workspace = true\n[dependencies]\nchrono = \"0.4\"\n",
        )
        .expect("core cargo");
        fs::write(root.join("crates/core/src/bad/mod.rs"), "").expect("mod.rs");

        // Terraform in terraform/ with gitignored terraform.tfvars
        fs::write(root.join(".gitignore"), "*.tfvars\n*.tfstate\n").expect("gitignore");
        fs::create_dir_all(root.join("terraform")).expect("tf dir");
        fs::write(root.join("terraform/terraform.tf"), "terraform {}\n").expect("tf");
        fs::write(root.join("terraform/terraform.tfvars"), "secret = \"x\"\n").expect("tfvars");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();

        assert!(
            msgs.iter()
                .any(|m| m.contains("Legacy Node.js hook commands")),
            "expected legacy hooks.json finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("Legacy Mold v1.x Node hook script")),
            "expected legacy .agents/hooks/on-stop.ts finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Legacy Turborepo skill")),
            "expected legacy turborepo skill finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("debug-task")),
            "expected missing debug-task skill finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Stale Turborepo")),
            "expected stale .turbo finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Found `mod.rs`")),
            "expected crates/core mod.rs finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Disallowed crate `chrono`")),
            "expected crates/core chrono finding, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("edition = \"2024\"")),
            "edition.workspace = true with workspace.package.edition = 2024 should pass, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("scripts/setup.sh")),
            "expected terraform/ auto-detection to run audit_terraform, got: {msgs:?}"
        );
        assert!(
            !msgs
                .iter()
                .any(|m| m.contains("Never commit terraform.tfstate")),
            "gitignored terraform.tfvars must not false-positive, got: {msgs:?}"
        );
    }
}
