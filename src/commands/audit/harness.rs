//! Antigravity harness, skill hygiene, Moon, and legacy Turborepo audit checks.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::{AuditFinding, AuditSeverity, rel_str};
use crate::commands::check_skills::{
    LockedSkillEntry, ProjectSkillEntry, is_es_toolkit_maintainer_skill_on_disk,
    is_es_toolkit_repo, read_skills_lock, scan_skills,
};

/// Antigravity's exact per-file rule cap (`24,000` bytes).
const AGENTS_MD_MAX_BYTES: usize = 24_000;

const NON_ANTIGRAVITY_PATHS: &[&str] = &[
    "CLAUDE.md",
    ".claude",
    ".cursor",
    ".cursorrules",
    ".codex",
    ".windsurfrules",
    ".github/copilot-instructions.md",
];

pub(super) fn audit_harness(
    project_root: &Path,
    has_moon: bool,
    has_legacy_turbo: bool,
    findings: &mut Vec<AuditFinding>,
) {
    // 1. Antigravity skill hygiene
    let skills = scan_skills(Some(project_root), false);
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
            file: Some(rel_str(project_root, Path::new(&overlap.project_path))),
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
                    "Non-Antigravity agent artifact `{stray}` detected. Mold v2.3 is Antigravity-only; remove unless intentionally needed."
                ),
                file: Some((*stray).to_owned()),
            });
        }
    }

    // 1b. Legacy Turborepo migration check
    if has_legacy_turbo {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "monorepo".to_owned(),
            message: "Legacy turbo.json detected. Mold standardizes monorepos on Moon (moonrepo.dev). Migrate with `pnpm add -D -w @moonrepo/cli && pnpm exec moon init && pnpm exec moon extension add migrate-turborepo && pnpm exec moon ext migrate-turborepo -- --cleanup` (or install `moon` via `proto`).".to_owned(),
            file: Some("turbo.json".to_owned()),
        });
    } else {
        audit_stale_turbo_refs(project_root, findings);
    }

    // 1b2. Legacy Turborepo skills, unscoped es-toolkit maintainer skills & skills-lock.json hygiene
    let lock_entries = read_skills_lock(project_root);
    let mut flagged_project_skills = BTreeSet::new();

    for proj_skill in &skills.project_skills {
        let skill_dir = Path::new(&proj_skill.path);
        if proj_skill.name == "turborepo" {
            flagged_project_skills.insert(proj_skill.name.clone());
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: "Legacy Turborepo skill detected. Remove `.agents/skills/turborepo` (or run `mold upgrade --cleanup-legacy`) after migrating to Moon.".to_owned(),
                file: Some(rel_str(project_root, skill_dir)),
            });
        } else if proj_skill.name == "add" {
            let skill_md = skill_dir.join("SKILL.md");
            if fs::read_to_string(&skill_md).is_ok_and(|c| {
                let lower = c.to_ascii_lowercase();
                lower.contains("turbo") || lower.contains("skills add")
            }) {
                flagged_project_skills.insert(proj_skill.name.clone());
                findings.push(AuditFinding {
                    severity: AuditSeverity::Hygiene,
                    category: "skills".to_owned(),
                    message: "Legacy v1.x `add` skill detected. Remove `.agents/skills/add` unless intentionally maintained.".to_owned(),
                    file: Some(rel_str(project_root, skill_dir)),
                });
            }
        } else if is_es_toolkit_maintainer_skill_on_disk(
            project_root,
            &proj_skill.name,
            skill_dir,
            &lock_entries,
        ) {
            flagged_project_skills.insert(proj_skill.name.clone());
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: format!(
                    "Unscoped `toss/es-toolkit` maintainer skill `{}` detected. Keep only consumer skills (`guide`, `migrate`, `recommend`) and remove maintainer skills via `mold upgrade --cleanup-legacy` (or `pnpm dlx skills remove {} -a antigravity -p -y`).",
                    proj_skill.name, proj_skill.name
                ),
                file: Some(rel_str(project_root, skill_dir)),
            });
        }
    }

    audit_skills_lock(
        project_root,
        has_legacy_turbo,
        &lock_entries,
        &skills.project_skills,
        &flagged_project_skills,
        findings,
    );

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
        audit_moon(project_root, findings);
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

    audit_compose(project_root, findings);
    audit_hooks(project_root, findings);
}

fn audit_compose(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    for legacy in ["docker-compose.yml", "docker-compose.yaml"] {
        if project_root.join(legacy).is_file() {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "compose".to_owned(),
                message: format!(
                    "Legacy `{legacy}` detected. Rename to canonical `compose.yaml` per Docker Compose v2 guidelines."
                ),
                file: Some(legacy.to_owned()),
            });
        }
    }

    let compose_path = project_root.join("compose.yaml");
    let Ok(raw) = fs::read_to_string(&compose_path) else {
        return;
    };

    let mut current_service: Option<String> = None;
    let mut service_has_healthcheck = false;
    let mut in_services = false;

    let check_service = |name: &str, has_hc: bool, findings: &mut Vec<AuditFinding>| {
        let lower = name.to_ascii_lowercase();
        let is_stateful = ["db", "postgres", "cache", "redis", "valkey"]
            .iter()
            .any(|k| lower == *k || lower.ends_with(&format!("-{k}")));
        if is_stateful && !has_hc {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "compose".to_owned(),
                message: format!(
                    "Service `{name}` in compose.yaml is missing a `healthcheck:` block (pg_isready / valkey-cli ping / redis-cli ping)."
                ),
                file: Some("compose.yaml".to_owned()),
            });
        }
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some(svc) = current_service.take() {
                check_service(&svc, service_has_healthcheck, findings);
            }
            in_services = trimmed == "services:";
            continue;
        }
        if !in_services {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 2 && trimmed.ends_with(':') {
            if let Some(svc) = current_service.take() {
                check_service(&svc, service_has_healthcheck, findings);
            }
            current_service = Some(trimmed.trim_end_matches(':').to_owned());
            service_has_healthcheck = false;
        } else if indent == 4 {
            if trimmed.starts_with("healthcheck:") {
                service_has_healthcheck = true;
            }
            if let Some(img) = trimmed.strip_prefix("image:") {
                let tag_spec = img.trim().trim_matches('"').trim_matches('\'');
                if !compose_image_has_pinned_tag(tag_spec) {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Recommended,
                        category: "compose".to_owned(),
                        message: format!(
                            "Image `{tag_spec}` in compose.yaml must use a pinned version tag (avoid `:latest` or untagged images)."
                        ),
                        file: Some("compose.yaml".to_owned()),
                    });
                }
            }
        }
    }
    if let Some(svc) = current_service.take() {
        check_service(&svc, service_has_healthcheck, findings);
    }
}

/// Checks whether a Docker image reference has a pinned digest or non-`latest` tag,
/// ignoring registry host ports (`localhost:5000/img`) and inspecting `${VAR:-default}` fallbacks.
fn compose_image_has_pinned_tag(image_ref: &str) -> bool {
    if image_ref.contains('@') {
        return true;
    }
    let last_segment = image_ref.rsplit('/').next().unwrap_or(image_ref);
    let Some((_, raw_tag)) = last_segment.split_once(':') else {
        return false;
    };
    let resolved = if let Some(inner) = raw_tag.strip_prefix("${").and_then(|s| s.strip_suffix('}'))
    {
        if let Some((_, default_val)) = inner.split_once(":-").or_else(|| inner.split_once('-')) {
            default_val
        } else {
            return true;
        }
    } else {
        raw_tag
    };
    !resolved.is_empty() && resolved != "latest"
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

    let contracts_moon = project_root.join("packages/contracts/moon.yml");
    let contracts_pkg = project_root.join("packages/contracts/package.json");
    if let Ok(moon_raw) = fs::read_to_string(&contracts_moon) {
        let has_vitest =
            fs::read_to_string(&contracts_pkg).is_ok_and(|pkg| pkg.contains("\"vitest\""));
        let excludes_test_changed =
            moon_raw.contains("inheritedTasks") && moon_raw.contains("test-changed");
        let replaces_verify_deps = moon_raw.contains("mergeDeps:") && moon_raw.contains("replace");
        if !has_vitest && (!excludes_test_changed || !replaces_verify_deps) {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "monorepo".to_owned(),
                message: r#"packages/contracts/moon.yml inherits TypeScript `test`/`test-changed` tasks without `vitest` installed (breaks `moon run :verify-fast`). Add `workspace.inheritedTasks.exclude: ["test", "test-changed"]` and override `verify-fast` with `options.mergeDeps: "replace"`."#.to_owned(),
                file: Some("packages/contracts/moon.yml".to_owned()),
            });
        }
    }
}

fn audit_skills_lock(
    project_root: &Path,
    has_legacy_turbo: bool,
    lock_entries: &[LockedSkillEntry],
    project_skills: &[ProjectSkillEntry],
    flagged_project_skills: &BTreeSet<String>,
    findings: &mut Vec<AuditFinding>,
) {
    if lock_entries.is_empty() {
        return;
    }

    let installed_names: BTreeSet<&str> = project_skills.iter().map(|s| s.name.as_str()).collect();
    let in_es_toolkit_repo = is_es_toolkit_repo(project_root);

    for entry in lock_entries {
        if flagged_project_skills.contains(&entry.name) {
            continue;
        }

        if !has_legacy_turbo && entry.is_turborepo_skill() {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: format!(
                    "Stale Turborepo skill `{}` found in `skills-lock.json`. Remove it (or run `mold upgrade --cleanup-legacy`) so `skills install` does not restore it.",
                    entry.name
                ),
                file: Some("skills-lock.json".to_owned()),
            });
        } else if !in_es_toolkit_repo && entry.is_es_toolkit_maintainer_skill() {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: format!(
                    "Stale `toss/es-toolkit` maintainer skill `{}` found in `skills-lock.json`. Remove it (or run `mold upgrade --cleanup-legacy`) so `skills install` does not restore it.",
                    entry.name
                ),
                file: Some("skills-lock.json".to_owned()),
            });
        } else if !installed_names.contains(entry.name.as_str()) {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "skills".to_owned(),
                message: format!(
                    "Stale skill `{}` in `skills-lock.json` is not installed under `.agents/skills/`. Remove the orphaned lock entry (or run `mold upgrade --cleanup-legacy`).",
                    entry.name
                ),
                file: Some("skills-lock.json".to_owned()),
            });
        }
    }
}
