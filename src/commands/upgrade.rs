//! Non-destructive harness & task-runner upgrader (`mold upgrade` / `mold sync-harness`).
//!
//! Syncs `.agents/hooks.json`, `.prototools`, `.moon/toolchains.yml`, and `.moon/tasks/*.yml`
//! (plus optional `pnpm-workspace.yaml` catalog bumps and legacy v1.x hook cleanup) without
//! ever touching application source code or custom `AGENTS.md` prose.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use regex::Regex;
use semver::Version;

use crate::cli::{Stack, UpgradeArgs};
use crate::commands::audit::discover_terraform_roots;
use crate::commands::check_skills::{
    is_es_toolkit_maintainer_skill_on_disk, is_es_toolkit_repo, prune_skills_lock_json,
    read_skills_lock, scan_skills_in,
};
use crate::commands::check_upstream::PortableBaseline;
use crate::commands::scaffold::{
    build_moon_toolchains_yml, build_prototools, detect_node_major, detect_pnpm_version,
    detect_rust_version, is_safety_guard_enabled, pkg_version_spec, set_safety_guard_enabled,
};

/// Classification of a single file operation planned or performed by `mold upgrade`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeAction {
    /// File does not exist yet and will be created.
    Create,
    /// File exists with different content and will be updated.
    Update,
    /// Legacy file will be removed (`--cleanup-legacy`).
    Delete,
    /// File already matches the latest Mold template.
    Unchanged,
}

/// A single file entry in an [`UpgradeReport`].
#[derive(Debug, Clone)]
pub struct UpgradeEntry {
    /// Workspace-relative path.
    pub path: String,
    /// Action planned or performed.
    pub action: UpgradeAction,
}

/// Summary of a `mold upgrade` execution.
#[derive(Debug, Clone)]
pub struct UpgradeReport {
    /// Target repository root.
    pub target_root: PathBuf,
    /// Whether this was a dry run.
    pub dry_run: bool,
    /// File-by-file results.
    pub entries: Vec<UpgradeEntry>,
}

/// Runs `mold upgrade` (`mold sync-harness`).
///
/// # Errors
///
/// Returns an error if `baseline.json` or templates cannot be read or file writes fail.
pub fn run(mold_root: &Path, args: &UpgradeArgs) -> Result<()> {
    let report = upgrade_project(mold_root, args)?;
    let mode = if report.dry_run {
        "Dry run (no files modified)"
    } else {
        "Applied"
    };
    println!(
        "Mold harness upgrade ({mode}) for {}:",
        report.target_root.display()
    );

    let mut changed = 0usize;
    let mut unchanged = 0usize;
    for entry in &report.entries {
        match entry.action {
            UpgradeAction::Create => {
                println!("  [create] {}", entry.path);
                changed += 1;
            }
            UpgradeAction::Update => {
                println!("  [update] {}", entry.path);
                changed += 1;
            }
            UpgradeAction::Delete => {
                println!("  [delete] {}", entry.path);
                changed += 1;
            }
            UpgradeAction::Unchanged => {
                unchanged += 1;
            }
        }
    }

    if changed == 0 {
        println!("  Everything is already up to date ({unchanged} files checked).");
    } else if report.dry_run {
        println!(
            "- {changed} file(s) would change, {unchanged} unchanged. Re-run without --dry-run to apply."
        );
    } else {
        println!("- {changed} file(s) updated, {unchanged} already up to date.");
    }
    Ok(())
}

/// Computes and optionally applies non-destructive Mold harness upgrades.
///
/// # Errors
///
/// Returns an error if templates or `baseline.json` cannot be read or I/O fails.
pub fn upgrade_project(mold_root: &Path, args: &UpgradeArgs) -> Result<UpgradeReport> {
    let root = fs::canonicalize(&args.target).unwrap_or_else(|_| args.target.clone());
    let baseline_path = mold_root.join("baseline.json");
    let baseline: PortableBaseline = serde_json::from_str(
        &fs::read_to_string(&baseline_path)
            .with_context(|| format!("reading {}", baseline_path.display()))?,
    )?;

    let is_monorepo = root.join(".moon/workspace.yml").is_file();
    let has_next =
        root.join("package.json").is_file() || root.join("apps/web/package.json").is_file();
    let has_rust =
        root.join("Cargo.toml").is_file() || root.join("services/api/Cargo.toml").is_file();
    let has_terraform = !discover_terraform_roots(&root).is_empty();

    let mut stacks = Vec::new();
    if has_next {
        stacks.push(Stack::Nextjs);
    }
    if has_rust {
        stacks.push(Stack::Rust);
    }

    let node_major = detect_node_major(baseline.node_lts.major.unwrap_or(26));
    let node_version = baseline
        .node_lts
        .version
        .as_deref()
        .unwrap_or("v26.15.1")
        .trim_start_matches('v')
        .to_owned();
    let pnpm_version = detect_pnpm_version(
        baseline
            .packages
            .get("pnpm")
            .and_then(|p| p.versions.get("latest"))
            .map_or("12.30.1", String::as_str),
    );
    let moon_version = baseline
        .packages
        .get("@moonrepo/cli")
        .and_then(|p| p.versions.get("latest"))
        .map_or("2.6.10", String::as_str)
        .to_owned();
    let rust_version = detect_rust_version(
        baseline
            .rust_stable
            .as_ref()
            .and_then(|r| r.version.as_deref())
            .unwrap_or("1.100.1"),
    );

    let init_templates = mold_root.join("skills/mold-init/resources/templates");
    let mut entries = Vec::new();

    // 1. Sync Mold's managed hooks into .agents/hooks.json while preserving custom user hooks
    //    and an already-enabled pre-tool-safety-guard.
    let hooks_raw = fs::read_to_string(init_templates.join("hooks.json.tmpl"))?;
    let existing_hooks = fs::read_to_string(root.join(".agents/hooks.json")).ok();
    let already_enabled = existing_hooks
        .as_deref()
        .is_some_and(is_safety_guard_enabled);
    let desired_managed = if args.safety_hooks || already_enabled {
        set_safety_guard_enabled(&hooks_raw, true)
    } else {
        hooks_raw
    };
    let hooks_content = merge_managed_hooks(
        existing_hooks.as_deref(),
        &desired_managed,
        args.cleanup_legacy,
    );
    sync_file(
        &root,
        ".agents/hooks.json",
        &hooks_content,
        args.dry_run,
        &mut entries,
    )?;

    // 2. Optional legacy v1.x/v2.1 cleanup (Node hooks, unscoped maintainer skills, stale skills-lock.json)
    if args.cleanup_legacy {
        cleanup_legacy_hooks(&root, args.dry_run, &mut entries)?;
        cleanup_legacy_skills(&root, args.dry_run, &mut entries)?;
    }

    // 3. Moon monorepo harness files (toolchains, .prototools, .moon/tasks/*)
    if is_monorepo {
        let prototools = build_prototools(
            &stacks,
            &moon_version,
            &node_version,
            &pnpm_version,
            &rust_version,
        );
        sync_file(
            &root,
            ".prototools",
            &prototools,
            args.dry_run,
            &mut entries,
        )?;

        let toolchains =
            build_moon_toolchains_yml(&stacks, &node_version, &pnpm_version, &rust_version);
        sync_file(
            &root,
            ".moon/toolchains.yml",
            &toolchains,
            args.dry_run,
            &mut entries,
        )?;

        if has_next {
            for (tmpl, dest) in [
                (
                    "moon/tasks-typescript.yml.tmpl",
                    ".moon/tasks/typescript.yml",
                ),
                ("moon/tasks-nextjs.yml.tmpl", ".moon/tasks/tag-nextjs.yml"),
            ] {
                let content = fs::read_to_string(init_templates.join(tmpl))?;
                sync_file(&root, dest, &content, args.dry_run, &mut entries)?;
            }
        }
        if has_rust {
            for (tmpl, dest) in [
                ("moon/tasks-rust.yml.tmpl", ".moon/tasks/rust.yml"),
                (
                    "moon/tasks-rust-backend.yml.tmpl",
                    ".moon/tasks/tag-backend.yml",
                ),
            ] {
                let content = fs::read_to_string(init_templates.join(tmpl))?;
                sync_file(&root, dest, &content, args.dry_run, &mut entries)?;
            }
        }
        if has_terraform {
            let content = fs::read_to_string(init_templates.join("moon/tasks-terraform.yml.tmpl"))?;
            sync_file(
                &root,
                ".moon/tasks/tag-terraform.yml",
                &content,
                args.dry_run,
                &mut entries,
            )?;
        }
    }

    // 4. Optional pnpm-workspace.yaml catalog version sync
    if args.catalog {
        let ws_path = root.join("pnpm-workspace.yaml");
        if ws_path.is_file() {
            let current = fs::read_to_string(&ws_path)?;
            let updated = sync_pnpm_catalog(&current, &baseline, node_major);
            sync_file(
                &root,
                "pnpm-workspace.yaml",
                &updated,
                args.dry_run,
                &mut entries,
            )?;
        }
    }

    Ok(UpgradeReport {
        target_root: root,
        dry_run: args.dry_run,
        entries,
    })
}

fn merge_managed_hooks(
    existing_raw: Option<&str>,
    desired_managed_raw: &str,
    cleanup_legacy: bool,
) -> String {
    let Some(existing_str) = existing_raw else {
        return desired_managed_raw.to_owned();
    };
    let (Ok(mut existing_val), Ok(managed_val)) = (
        serde_json::from_str::<serde_json::Value>(existing_str),
        serde_json::from_str::<serde_json::Value>(desired_managed_raw),
    ) else {
        return desired_managed_raw.to_owned();
    };
    let (Some(existing_obj), Some(managed_obj)) =
        (existing_val.as_object_mut(), managed_val.as_object())
    else {
        return desired_managed_raw.to_owned();
    };

    // Preserve user-defined top-level hook blocks while pruning legacy Mold v1.x Node hook entries.
    let mut has_custom = false;
    let legacy_keys: Vec<String> = existing_obj
        .iter()
        .filter_map(|(k, v)| {
            if managed_obj.contains_key(k) {
                return None;
            }
            let rendered = v.to_string();
            let is_legacy_mold = k == "legacy"
                || rendered.contains("hooks/post-edit")
                || rendered.contains("hooks/on-stop")
                || rendered.contains("node ./hooks/");
            if is_legacy_mold {
                Some(k.clone())
            } else {
                has_custom = true;
                None
            }
        })
        .collect();

    if !has_custom {
        return desired_managed_raw.to_owned();
    }

    if cleanup_legacy {
        for k in legacy_keys {
            existing_obj.remove(&k);
        }
    }
    for (k, v) in managed_obj {
        existing_obj.insert(k.clone(), v.clone());
    }
    serde_json::to_string_pretty(&existing_val)
        .map(|s| format!("{s}\n"))
        .unwrap_or_else(|_| desired_managed_raw.to_owned())
}

fn sync_file(
    root: &Path,
    rel_path: &str,
    desired: &str,
    dry_run: bool,
    entries: &mut Vec<UpgradeEntry>,
) -> Result<()> {
    let dest = root.join(rel_path);
    let action = match fs::read_to_string(&dest) {
        Ok(existing) if existing == desired => UpgradeAction::Unchanged,
        Ok(_) => UpgradeAction::Update,
        Err(_) => UpgradeAction::Create,
    };

    if !dry_run && matches!(action, UpgradeAction::Create | UpgradeAction::Update) {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, desired)?;
    }

    entries.push(UpgradeEntry {
        path: rel_path.to_owned(),
        action,
    });
    Ok(())
}

fn cleanup_legacy_hooks(root: &Path, dry_run: bool, entries: &mut Vec<UpgradeEntry>) -> Result<()> {
    let hooks_dir = root.join(".agents/hooks");
    let Ok(read_dir) = fs::read_dir(&hooks_dir) else {
        return Ok(());
    };
    let mut legacy_files: Vec<PathBuf> = read_dir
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

    for file in &legacy_files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if !dry_run {
            fs::remove_file(file)?;
        }
        entries.push(UpgradeEntry {
            path: rel,
            action: UpgradeAction::Delete,
        });
    }

    if !dry_run
        && !legacy_files.is_empty()
        && fs::read_dir(&hooks_dir)
            .map(|mut d| d.next().is_none())
            .unwrap_or(false)
    {
        let _ = fs::remove_dir(&hooks_dir);
    }
    Ok(())
}

fn cleanup_legacy_skills(
    root: &Path,
    dry_run: bool,
    entries: &mut Vec<UpgradeEntry>,
) -> Result<()> {
    let has_legacy_turbo = root.join("turbo.json").is_file() || root.join("turbo.jsonc").is_file();
    let lock_entries = read_skills_lock(root);
    let skills_scan = scan_skills_in(None, Some(root), false);

    let mut removed_names = BTreeSet::new();
    for proj_skill in &skills_scan.project_skills {
        let skill_dir = Path::new(&proj_skill.path);
        let remove_turbo = !has_legacy_turbo && proj_skill.name == "turborepo";
        let remove_es_maintainer = is_es_toolkit_maintainer_skill_on_disk(
            root,
            &proj_skill.name,
            skill_dir,
            &lock_entries,
        );
        if remove_turbo || remove_es_maintainer {
            let rel = skill_dir
                .strip_prefix(root)
                .unwrap_or(skill_dir)
                .to_string_lossy()
                .replace('\\', "/");
            if !dry_run && skill_dir.exists() {
                fs::remove_dir_all(skill_dir)?;
            }
            removed_names.insert(proj_skill.name.clone());
            entries.push(UpgradeEntry {
                path: rel,
                action: UpgradeAction::Delete,
            });
        }
    }

    let lock_path = root.join("skills-lock.json");
    if lock_path.is_file() {
        let raw_lock = fs::read_to_string(&lock_path)?;
        let remaining_installed: BTreeSet<&str> = skills_scan
            .project_skills
            .iter()
            .map(|s| s.name.as_str())
            .filter(|name| !removed_names.contains(*name))
            .collect();
        let in_es_toolkit_repo = is_es_toolkit_repo(root);

        if let Some(updated_lock) = prune_skills_lock_json(&raw_lock, |entry| {
            (!has_legacy_turbo && entry.is_turborepo_skill())
                || (!in_es_toolkit_repo && entry.is_es_toolkit_maintainer_skill())
                || removed_names.contains(&entry.name)
                || !remaining_installed.contains(entry.name.as_str())
        }) {
            sync_file(root, "skills-lock.json", &updated_lock, dry_run, entries)?;
        }
    }

    Ok(())
}

fn sync_pnpm_catalog(yaml: &str, baseline: &PortableBaseline, node_major: u32) -> String {
    let Ok(entry_re) =
        Regex::new(r#"^(\s*)(["']?)([@\w/.-]+)(["']?\s*:\s*)(["']?)([^"'\s#]+)(["']?)(.*)$"#)
    else {
        return yaml.to_owned();
    };
    let mut in_catalog = false;
    let mut out = Vec::new();

    for line in yaml.lines() {
        let trimmed = line.trim();
        if trimmed == "catalog:" {
            in_catalog = true;
            out.push(line.to_owned());
            continue;
        }
        if in_catalog
            && !line.starts_with(' ')
            && !line.starts_with('\t')
            && !trimmed.is_empty()
            && !trimmed.starts_with('#')
        {
            in_catalog = false;
        }

        if in_catalog
            && let Some(caps) = entry_re.captures(line)
            && let (
                Some(indent),
                Some(q1),
                Some(name),
                Some(sep),
                Some(q2),
                Some(current_spec),
                Some(q3),
                Some(tail),
            ) = (
                caps.get(1),
                caps.get(2),
                caps.get(3),
                caps.get(4),
                caps.get(5),
                caps.get(6),
                caps.get(7),
                caps.get(8),
            )
        {
            let pkg_name = name.as_str();
            let cur_spec = current_spec.as_str();
            let next_spec = if pkg_name == "@types/node" {
                upgrade_types_node_spec(cur_spec, node_major)
            } else if pkg_name == "@tailwindcss/postcss"
                && baseline.packages.contains_key("tailwindcss")
            {
                let target = pkg_version_spec(baseline, "tailwindcss", cur_spec, "latest");
                (!should_preserve_existing_spec(cur_spec, &target)).then_some(target)
            } else if baseline.packages.contains_key(pkg_name) {
                let prefer_tag = if pkg_name == "drizzle-orm" || pkg_name == "drizzle-kit" {
                    "rc"
                } else {
                    "latest"
                };
                let target = pkg_version_spec(baseline, pkg_name, cur_spec, prefer_tag);
                (!should_preserve_existing_spec(cur_spec, &target)).then_some(target)
            } else {
                None
            };

            if let Some(spec) = next_spec {
                let open_q = if q2.as_str().is_empty() {
                    "\""
                } else {
                    q2.as_str()
                };
                let close_q = if q3.as_str().is_empty() {
                    "\""
                } else {
                    q3.as_str()
                };
                out.push(format!(
                    "{}{}{}{}{}{}{}{}",
                    indent.as_str(),
                    q1.as_str(),
                    pkg_name,
                    sep.as_str(),
                    open_q,
                    spec,
                    close_q,
                    tail.as_str()
                ));
                continue;
            }
        }
        out.push(line.to_owned());
    }

    let mut rendered = out.join("\n");
    if yaml.ends_with('\n') {
        rendered.push('\n');
    }
    rendered
}

/// Computes an upgraded `@types/node` spec only when `current_spec` is below `^{node_major}.0.0`
/// (or unparseable), avoiding noisy downgrades such as `^26.6.12` -> `^26.0.0`.
fn upgrade_types_node_spec(current_spec: &str, node_major: u32) -> Option<String> {
    let floor = Version::new(u64::from(node_major), 0, 0);
    if let Some((prefix, ver)) = parse_spec_version(current_spec)
        && matches!(prefix, "^" | "~" | ">=" | "")
        && ver >= floor
    {
        return None;
    }
    Some(format!("^{node_major}.0.0"))
}

/// Returns `true` when `current_spec` already uses the same range policy as `target_spec` (caret
/// range vs. exact pin) and specifies an equal or higher semver version.
fn should_preserve_existing_spec(current_spec: &str, target_spec: &str) -> bool {
    let (Some((cur_prefix, cur_ver)), Some((tgt_prefix, tgt_ver))) = (
        parse_spec_version(current_spec),
        parse_spec_version(target_spec),
    ) else {
        return false;
    };
    cur_prefix == tgt_prefix && cur_ver >= tgt_ver
}

fn parse_spec_version(spec: &str) -> Option<(&str, Version)> {
    let trimmed = spec.trim();
    let (prefix, rest) = if let Some(r) = trimmed.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = trimmed.strip_prefix('^') {
        ("^", r)
    } else if let Some(r) = trimmed.strip_prefix('~') {
        ("~", r)
    } else if let Some(r) = trimmed.strip_prefix('=') {
        ("", r)
    } else {
        ("", trimmed)
    };

    if let Ok(v) = Version::parse(rest) {
        return Some((prefix, v));
    }
    // Support shorthand major (`^26`) or major.minor (`^26.6`) specs in catalogs.
    let mut parts = rest.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = match parts.next() {
        Some(m) => m.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((prefix, Version::new(major, minor, 0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn upgrade_syncs_harness_non_destructively_and_cleans_legacy_hooks() {
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".moon")).expect("moon");
        fs::write(root.join(".moon/workspace.yml"), "projects:\n  globs: []\n").expect("ws");
        fs::create_dir_all(root.join("apps/web/src")).expect("web");
        fs::write(root.join("apps/web/package.json"), "{}\n").expect("pkg");
        fs::write(root.join("apps/web/src/custom.ts"), "export const x = 1;\n").expect("app code");
        fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n").expect("cargo");
        fs::create_dir_all(root.join("terraform")).expect("tf");
        fs::write(root.join("terraform/terraform.tf"), "terraform {}\n").expect("tf file");
        fs::write(root.join("AGENTS.md"), "# Custom Project Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents/hooks")).expect("hooks dir");
        fs::write(root.join(".agents/hooks.json"), "{\"legacy\":true}\n").expect("hooks.json");
        fs::write(root.join(".agents/hooks/on-stop.ts"), "export {};\n").expect("legacy hook");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "catalog:\n  knip: \"^6.0.0\"\n  my-custom-pkg: \"^1.0.0\"\n",
        )
        .expect("ws yaml");

        // Dry run must not write or delete
        let dry = upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: true,
                catalog: true,
                cleanup_legacy: true,
                safety_hooks: false,
            },
        )
        .expect("dry run");
        assert!(
            dry.entries
                .iter()
                .any(|e| e.action == UpgradeAction::Create)
        );
        assert!(
            dry.entries
                .iter()
                .any(|e| e.action == UpgradeAction::Update)
        );
        assert!(
            dry.entries
                .iter()
                .any(|e| e.action == UpgradeAction::Delete)
        );
        assert!(root.join(".agents/hooks/on-stop.ts").is_file());

        // Apply upgrade
        let applied = upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: true,
                cleanup_legacy: true,
                safety_hooks: false,
            },
        )
        .expect("apply");
        assert!(
            applied
                .entries
                .iter()
                .any(|e| e.path == ".moon/tasks/tag-backend.yml")
        );
        assert!(
            applied
                .entries
                .iter()
                .any(|e| e.path == ".moon/tasks/tag-terraform.yml")
        );
        assert!(!root.join(".agents/hooks/on-stop.ts").exists());
        assert!(
            fs::read_to_string(root.join(".agents/hooks.json"))
                .expect("hooks")
                .contains("mold hook post-edit")
        );

        // App code & custom AGENTS.md untouched
        assert_eq!(
            fs::read_to_string(root.join("apps/web/src/custom.ts")).expect("custom.ts"),
            "export const x = 1;\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md")).expect("agents.md"),
            "# Custom Project Rules\n"
        );

        // Custom catalog entry preserved while baseline entry updated
        let ws_yaml = fs::read_to_string(root.join("pnpm-workspace.yaml")).expect("ws yaml");
        assert!(ws_yaml.contains("my-custom-pkg: \"^1.0.0\""));
        assert!(!ws_yaml.contains("knip: \"^6.0.0\""));

        // Second run is idempotent (all Unchanged)
        let second = upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: true,
                cleanup_legacy: true,
                safety_hooks: false,
            },
        )
        .expect("second");
        assert!(
            second
                .entries
                .iter()
                .all(|e| e.action == UpgradeAction::Unchanged)
        );
    }

    #[test]
    fn catalog_sync_preserves_higher_types_node_and_bumps_older_majors() {
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let baseline: PortableBaseline = serde_json::from_str(
            &fs::read_to_string(mold_root.join("baseline.json")).expect("baseline.json"),
        )
        .expect("parse baseline");

        // Repo intentionally pinned a higher @types/node minor (^26.6.12) and higher knip (^99.1.0)
        let yaml_higher = concat!(
            "catalog:\n",
            "  \"@types/node\": \"^26.6.12\"\n",
            "  knip: \"^99.1.0\"\n",
            "  oxfmt: \"^0.80.0\"\n",
        );
        let synced_higher = sync_pnpm_catalog(yaml_higher, &baseline, 26);
        assert!(
            synced_higher.contains("\"@types/node\": \"^26.6.12\""),
            "@types/node ^26.6.12 must not be downgraded to ^26.0.0, got:\n{synced_higher}"
        );
        assert!(
            synced_higher.contains("knip: \"^99.1.0\""),
            "higher semver catalog range must not be downgraded, got:\n{synced_higher}"
        );
        assert!(
            !synced_higher.contains("oxfmt: \"^0.80.0\""),
            "unpinned 0.x oxfmt range must still be normalized to exact baseline pin, got:\n{synced_higher}"
        );

        // Older Node major (^22.14.0) IS bumped to ^26.0.0
        let yaml_older = "catalog:\n  \"@types/node\": \"^22.14.0\"\n";
        let synced_older = sync_pnpm_catalog(yaml_older, &baseline, 26);
        assert_eq!(synced_older, "catalog:\n  \"@types/node\": \"^26.0.0\"\n");
    }

    #[test]
    fn cleanup_legacy_prunes_es_toolkit_maintainer_skills_and_stale_skills_lock() {
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".agents/skills/pr-review")).expect("pr-review");
        fs::write(
            root.join(".agents/skills/pr-review/SKILL.md"),
            "---\nname: pr-review\n---\nReview es-toolkit PRs.\n",
        )
        .expect("pr-review skill");

        // User's own custom `release` skill unrelated to es-toolkit MUST be preserved
        fs::create_dir_all(root.join(".agents/skills/release")).expect("custom release");
        fs::write(
            root.join(".agents/skills/release/SKILL.md"),
            "---\nname: release\n---\nDeploy our internal SaaS app.\n",
        )
        .expect("custom release skill");

        // Valid consumer skill from es-toolkit MUST be preserved
        fs::create_dir_all(root.join(".agents/skills/guide")).expect("guide");
        fs::write(
            root.join(".agents/skills/guide/SKILL.md"),
            "---\nname: guide\n---\nes-toolkit usage guide.\n",
        )
        .expect("guide skill");

        fs::write(
            root.join("skills-lock.json"),
            r#"{
  "skills": {
    "guide": {
      "computedHash": "abc",
      "source": "toss/es-toolkit",
      "sourceType": "github"
    },
    "pr-review": {
      "computedHash": "def",
      "source": "toss/es-toolkit",
      "sourceType": "github"
    },
    "turborepo": {
      "computedHash": "123",
      "source": "vercel/turborepo",
      "sourceType": "github"
    }
  },
  "version": 2
}
"#,
        )
        .expect("skills-lock.json");

        upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: false,
                cleanup_legacy: true,
                safety_hooks: false,
            },
        )
        .expect("upgrade cleanup");

        assert!(!root.join(".agents/skills/pr-review").exists());
        assert!(
            root.join(".agents/skills/release").is_dir(),
            "custom user release skill must be preserved"
        );
        assert!(root.join(".agents/skills/guide").is_dir());

        let updated_lock = fs::read_to_string(root.join("skills-lock.json")).expect("read lock");
        assert!(updated_lock.contains("\"guide\""));
        assert!(!updated_lock.contains("\"pr-review\""));
        assert!(!updated_lock.contains("\"turborepo\""));
    }

    #[test]
    fn upgrade_preserves_enabled_pre_tool_safety_guard() {
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        // Enable via --safety-hooks
        upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: false,
                cleanup_legacy: false,
                safety_hooks: true,
            },
        )
        .expect("enable safety hooks");
        let after_enable = fs::read_to_string(root.join(".agents/hooks.json")).expect("hooks");
        assert!(after_enable.contains("\"enabled\": true"));

        // Plain subsequent upgrade WITHOUT --safety-hooks must preserve enabled: true
        upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: false,
                cleanup_legacy: false,
                safety_hooks: false,
            },
        )
        .expect("subsequent upgrade");
        let after_second = fs::read_to_string(root.join(".agents/hooks.json")).expect("hooks 2");
        assert!(after_second.contains("\"enabled\": true"));
    }

    #[test]
    fn upgrade_preserves_custom_user_hooks_in_hooks_json() {
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".agents")).expect("agents");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{
  "my-team-hook": {
    "SessionStart": [{ "type": "command", "command": "./scripts/welcome.sh" }]
  },
  "old-node-hook": {
    "PostToolUse": [{ "matcher": "edit_file", "hooks": [{ "command": "node ./hooks/post-edit.ts" }] }]
  }
}
"#,
        )
        .expect("hooks.json");

        upgrade_project(
            &mold_root,
            &UpgradeArgs {
                target: root.to_path_buf(),
                dry_run: false,
                catalog: false,
                cleanup_legacy: true,
                safety_hooks: false,
            },
        )
        .expect("upgrade");

        let hooks = fs::read_to_string(root.join(".agents/hooks.json")).expect("hooks");
        assert!(hooks.contains("\"my-team-hook\""));
        assert!(hooks.contains("\"pre-tool-safety-guard\""));
        assert!(hooks.contains("\"post-edit-mark-dirty\""));
        assert!(hooks.contains("\"stop-verify-fast\""));
        assert!(!hooks.contains("\"old-node-hook\""));
    }
}
