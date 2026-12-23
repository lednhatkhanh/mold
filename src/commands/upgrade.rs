//! Non-destructive harness & task-runner upgrader (`mold upgrade` / `mold sync-harness`).
//!
//! Syncs `.agents/hooks.json`, `.prototools`, `.moon/toolchains.yml`, and `.moon/tasks/*.yml`
//! (plus optional `pnpm-workspace.yaml` catalog bumps and legacy v1.x hook cleanup) without
//! ever touching application source code or custom `AGENTS.md` prose.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use regex::Regex;

use crate::cli::{Stack, UpgradeArgs};
use crate::commands::audit::discover_terraform_roots;
use crate::commands::check_upstream::PortableBaseline;
use crate::commands::scaffold::{
    build_moon_toolchains_yml, build_prototools, detect_node_major, detect_pnpm_version,
    detect_rust_version, pkg_version_spec,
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

    // 1. Always sync native Rust Antigravity hooks.json
    let hooks_content = fs::read_to_string(init_templates.join("hooks.json.tmpl"))?;
    sync_file(
        &root,
        ".agents/hooks.json",
        &hooks_content,
        args.dry_run,
        &mut entries,
    )?;

    // 2. Optional legacy v1.x Node hook cleanup
    if args.cleanup_legacy {
        cleanup_legacy_hooks(&root, args.dry_run, &mut entries)?;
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
            let next_spec = if pkg_name == "@types/node" {
                Some(format!("^{node_major}.0.0"))
            } else if pkg_name == "@tailwindcss/postcss"
                && baseline.packages.contains_key("tailwindcss")
            {
                Some(pkg_version_spec(
                    baseline,
                    "tailwindcss",
                    current_spec.as_str(),
                    "latest",
                ))
            } else if baseline.packages.contains_key(pkg_name) {
                let prefer_tag = if pkg_name == "drizzle-orm" || pkg_name == "drizzle-kit" {
                    "rc"
                } else {
                    "latest"
                };
                Some(pkg_version_spec(
                    baseline,
                    pkg_name,
                    current_spec.as_str(),
                    prefer_tag,
                ))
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
}
