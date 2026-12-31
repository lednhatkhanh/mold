//! Deterministic polyglot scaffolder (`mold init` / `mold scaffold`).

mod compose;
mod contracts;
mod moon;
mod nextjs;
mod rust;
mod templates;
mod terraform;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::cli::{ScaffoldArgs, Stack, Topology};
use crate::commands::check_skills::scan_skills;
use crate::commands::check_upstream::PortableBaseline;

pub use compose::scaffold_compose;
pub use contracts::{
    RustApiTarget, ensure_catalog_entries, resolve_rust_api_target, scaffold_contracts,
};
pub use moon::{build_moon_toolchains_yml, build_prototools};
pub use nextjs::build_app_layout_tsx;
pub use rust::{RustScaffoldSpec, build_rust_crate_cargo_toml, write_rust_sources};
pub use templates::{
    FileMode, TemplateWriter, WriteMode, copy_template, crate_major_minor, is_safety_guard_enabled,
    merge_managed_hooks, pkg_version_spec, resolve_project_name, set_safety_guard_enabled,
    write_rendered,
};
pub use terraform::scaffold_terraform;

pub(crate) use templates::{detect_node_major, detect_pnpm_version, detect_rust_version};

/// Result of scaffolding a project.
#[derive(Debug)]
pub struct ScaffoldResult {
    /// Files newly written or overwritten.
    pub written: Vec<PathBuf>,
    /// Existing files preserved because `--force` was not passed.
    pub skipped: Vec<PathBuf>,
    /// Antigravity-only (`-a antigravity`) project skill install commands.
    pub skill_commands: Vec<String>,
    /// Global Antigravity skills reused without duplication.
    pub reused_global_skills: Vec<String>,
}

/// Runs `mold init` / `mold scaffold`.
///
/// # Errors
///
/// Returns an error if arguments are invalid, templates cannot be read, or writes fail.
pub fn run(mold_root: &Path, args: &ScaffoldArgs) -> Result<()> {
    let result = scaffold_project(mold_root, args)?;
    let stacks_label: Vec<&str> = args
        .stacks
        .iter()
        .map(|s| match s {
            Stack::Nextjs => "nextjs",
            Stack::Rust => "rust",
        })
        .collect();
    let project_name = resolve_project_name(&args.target, args.name.as_deref());
    let topology_label = match args.topology {
        Topology::Single => "single",
        Topology::Monorepo => "monorepo",
    };

    println!(
        "Scaffolded Mold v3.1 project \"{project_name}\" ({topology_label} | stacks: {}{}) into {}",
        stacks_label.join(","),
        if args.terraform { " + terraform" } else { "" },
        args.target.display()
    );
    println!("- Files written: {}", result.written.len());
    if !result.skipped.is_empty() {
        println!(
            "- Files skipped (already exist; pass --force to overwrite): {}",
            result.skipped.len()
        );
    }
    if !result.reused_global_skills.is_empty() {
        println!(
            "- Reused global Antigravity skills (not duplicated): {}",
            result.reused_global_skills.join(", ")
        );
    }
    if !result.skill_commands.is_empty() && !args.skills {
        println!("- Project skill commands to run next (or re-run with --skills):");
        for cmd in &result.skill_commands {
            println!("    {cmd}");
        }
    }
    Ok(())
}

/// Scaffolds a Mold v3.1 project deterministically.
///
/// # Errors
///
/// Returns an error if invalid topology/stack combinations are requested or I/O fails.
pub fn scaffold_project(mold_root: &Path, args: &ScaffoldArgs) -> Result<ScaffoldResult> {
    let unique_stacks: Vec<Stack> = {
        let mut out = Vec::new();
        for &s in &args.stacks {
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    };

    if unique_stacks.is_empty() {
        bail!("at least one stack must be specified (--stacks nextjs or --stacks rust)");
    }
    if args.topology == Topology::Single && unique_stacks.len() > 1 {
        bail!("multiple stacks require --topology monorepo (Moon)");
    }
    if args.contracts
        && (!unique_stacks.contains(&Stack::Nextjs)
            || !unique_stacks.contains(&Stack::Rust)
            || args.topology != Topology::Monorepo)
    {
        bail!("--contracts requires a Moon monorepo with both --stacks nextjs,rust");
    }

    let baseline_path = mold_root.join("baseline.json");
    let baseline: PortableBaseline = serde_json::from_str(
        &fs::read_to_string(&baseline_path)
            .with_context(|| format!("reading {}", baseline_path.display()))?,
    )?;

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
            .map_or("12.31.0", String::as_str),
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
            .unwrap_or("1.101.0"),
    );
    let rust_edition = baseline
        .rust_stable
        .as_ref()
        .and_then(|r| r.edition.as_deref())
        .unwrap_or("2024");
    let tf_version = baseline
        .terraform
        .as_ref()
        .and_then(|t| t.version.as_deref())
        .unwrap_or("1.17.3");
    let tf_minor = tf_version.split('.').take(2).collect::<Vec<_>>().join(".");
    let google_major = baseline
        .terraform
        .as_ref()
        .and_then(|t| t.providers.get("hashicorp/google"))
        .and_then(|v| v.split('.').next())
        .unwrap_or("8");

    let has_next = unique_stacks.contains(&Stack::Nextjs);
    let has_rust = unique_stacks.contains(&Stack::Rust);
    let is_monorepo = args.topology == Topology::Monorepo;
    let has_any_db = (has_next && args.drizzle) || (has_rust && args.rust_db);

    fs::create_dir_all(&args.target)?;
    let root = fs::canonicalize(&args.target).unwrap_or_else(|_| args.target.clone());
    let project_name = resolve_project_name(&root, args.name.as_deref());
    let app_root = if is_monorepo {
        root.join("apps/web")
    } else {
        root.clone()
    };
    let rust_root = if is_monorepo {
        root.join("services/api")
    } else {
        root.clone()
    };
    let rust_crate_name = if is_monorepo {
        format!("{project_name}-api")
    } else {
        project_name.clone()
    };
    let rust_crate_ident = rust_crate_name.replace('-', "_");
    let stylesheet_path = if is_monorepo {
        "apps/web/src/app/globals.css"
    } else {
        "src/app/globals.css"
    };

    let mut replacements: BTreeMap<&str, String> = BTreeMap::new();
    replacements.insert("__PROJECT_NAME__", project_name.clone());
    replacements.insert("__STYLESHEET_PATH__", stylesheet_path.to_owned());
    replacements.insert("__CRATE_NAME__", rust_crate_name.clone());
    replacements.insert("__CRATE_IDENT__", rust_crate_ident.clone());
    replacements.insert("__RUST_VERSION__", rust_version.clone());
    replacements.insert("__TF_MINOR__", tf_minor);
    replacements.insert("__GOOGLE_MAJOR__", google_major.to_owned());
    replacements.insert(
        "__ENABLE_DATABASE_SECRET__",
        if has_any_db { "true" } else { "false" }.to_owned(),
    );

    let init_templates = mold_root.join("skills/mold-init/resources/templates");
    let rust_templates = mold_root.join("skills/mold-add-rust/resources/templates");
    let tf_templates = mold_root.join("skills/mold-add-terraform/resources/templates");

    let mut writer = TemplateWriter::new(WriteMode::from_force(args.force));

    // 1. Universal Antigravity harness files (zero Node dependency!)
    writer.copy_template(
        &init_templates.join("gitignore.tmpl"),
        &root.join(".gitignore"),
        &replacements,
        FileMode::Regular,
    )?;
    let next_agents_tmpl = fs::read_to_string(init_templates.join("AGENTS.md.tmpl"))?;
    writer.write_rendered(
        &root.join("AGENTS.md"),
        &templates::compose_agents_md(args, &unique_stacks, &next_agents_tmpl),
        FileMode::Regular,
    )?;
    let hooks_raw = fs::read_to_string(init_templates.join("hooks.json.tmpl"))?;
    let hooks_path = root.join(".agents/hooks.json");
    if hooks_path.is_file() {
        let existing_hooks = fs::read_to_string(&hooks_path)?;
        let _: serde_json::Value = serde_json::from_str(&existing_hooks).with_context(|| {
            format!(
                "malformed {} (refusing to overwrite custom hooks)",
                hooks_path.display()
            )
        })?;
        let keep_safety_enabled =
            args.safety_hooks || templates::is_safety_guard_enabled(&existing_hooks);
        let hooks_content = if keep_safety_enabled {
            templates::set_safety_guard_enabled(&hooks_raw, true)
        } else {
            hooks_raw
        };
        let merged_hooks =
            templates::merge_managed_hooks(Some(&existing_hooks), &hooks_content, false);
        writer.write_rendered_force(&hooks_path, &merged_hooks, FileMode::Regular)?;
    } else {
        let hooks_content = if args.safety_hooks {
            templates::set_safety_guard_enabled(&hooks_raw, true)
        } else {
            hooks_raw
        };
        writer.write_rendered(&hooks_path, &hooks_content, FileMode::Regular)?;
    }

    // 2. Moon monorepo configuration
    if is_monorepo {
        moon::scaffold_moon(
            &init_templates,
            &root,
            &unique_stacks,
            &moon_version,
            &node_version,
            &pnpm_version,
            &rust_version,
            args.terraform,
            &replacements,
            &mut writer,
        )?;
    }

    // 3. Next.js + TypeScript stack
    if has_next {
        nextjs::scaffold_nextjs(
            &init_templates,
            &root,
            &app_root,
            &project_name,
            &baseline,
            node_major,
            &pnpm_version,
            &moon_version,
            args,
            &replacements,
            &mut writer,
        )?;
    }

    // 4. Rust Axum backend stack (stateless core by default; opt-in --rust-db & --rust-cache)
    if has_rust {
        let rust_spec = RustScaffoldSpec {
            rust_templates: &rust_templates,
            root: &root,
            rust_root: &rust_root,
            crate_name: &rust_crate_name,
            crate_ident: &rust_crate_ident,
            rust_version: &rust_version,
            rust_edition,
            baseline: &baseline,
            is_monorepo,
            with_db: args.rust_db,
            with_cache: args.rust_cache,
            with_contracts: args.contracts,
            replacements: &replacements,
        };
        rust::scaffold_rust(&rust_spec, &mut writer)?;
    }

    // 4b. OpenAPI -> TypeScript contracts package (Moon nextjs + rust)
    if args.contracts {
        let api_target = contracts::resolve_rust_api_target(&root, None)?;
        contracts::scaffold_contracts(&root, &project_name, &api_target, &baseline, &mut writer)?;
    }

    // 4c. Opt-in local dev Compose (Postgres + optional Valkey)
    if args.compose {
        compose::scaffold_compose(&root, &project_name, args.redis, &mut writer)?;
    }

    // 5. GCP Terraform infrastructure (opt-in)
    if args.terraform {
        scaffold_terraform(
            &tf_templates,
            &root,
            is_monorepo,
            &replacements,
            &mut writer,
        )?;
    }

    // 6. Compute Antigravity-only (-a antigravity) project skill commands
    let (skill_commands, reused_global_skills) =
        compute_skill_plan(is_monorepo, has_next, has_rust, args);

    if args.install && has_next {
        let status = Command::new("pnpm")
            .arg("install")
            .current_dir(&root)
            .status()
            .context("running pnpm install")?;
        if !status.success() {
            bail!("pnpm install failed");
        }
        // Normalize generated JSON/Markdown/TOML formatting with oxfmt so `:verify-fast` passes immediately.
        let _ = Command::new("pnpm")
            .args(["exec", "oxfmt"])
            .current_dir(&root)
            .status();
    }
    if args.skills {
        for cmd in &skill_commands {
            let parts: Vec<&str> = cmd.split_whitespace().collect();
            if let Some((bin, rest)) = parts.split_first() {
                let status = Command::new(bin)
                    .args(rest)
                    .current_dir(&root)
                    .status()
                    .with_context(|| format!("running {cmd}"))?;
                if !status.success() {
                    bail!("skill command failed: {cmd}");
                }
            }
        }
    }

    let (written, skipped) = writer.into_parts();
    Ok(ScaffoldResult {
        written,
        skipped,
        skill_commands,
        reused_global_skills,
    })
}

fn compute_skill_plan(
    is_monorepo: bool,
    has_next: bool,
    has_rust: bool,
    args: &ScaffoldArgs,
) -> (Vec<String>, Vec<String>) {
    let skills_report = scan_skills(None, false);
    let global_set: BTreeSet<String> = skills_report
        .global_skills
        .into_iter()
        .map(|s| s.name)
        .collect();
    let mut skill_commands = Vec::new();
    let mut reused_global_skills = Vec::new();

    if is_monorepo && has_next {
        if global_set.contains("debug-task") {
            reused_global_skills.push("debug-task".to_owned());
        } else {
            skill_commands.push(
                "pnpm dlx skills add titon/moon --skill debug-task -a antigravity -p -y".to_owned(),
            );
        }
    }

    if has_next {
        for (key, cmd) in [
            (
                "react-aria",
                "pnpm dlx skills add https://react-aria.adobe.com -a antigravity -p -y",
            ),
            (
                "next-safe-action",
                "pnpm dlx skills add next-safe-action/skills -a antigravity -p --exclude safe-action-forms -y",
            ),
            (
                "es-toolkit",
                "pnpm dlx skills add toss/es-toolkit --skill guide --skill migrate --skill recommend -a antigravity -p -y",
            ),
        ] {
            if global_set.contains(key) {
                reused_global_skills.push(key.to_owned());
            } else {
                skill_commands.push(cmd.to_owned());
            }
        }
        if args.auth && !global_set.contains("better-auth") {
            skill_commands
                .push("pnpm dlx skills add better-auth/skills -a antigravity -p -y".to_owned());
        }
        if args.drizzle {
            skill_commands.push("pnpm approve drizzle-kit".to_owned());
        }
    }

    if has_rust {
        for name in [
            "rust-best-practices",
            "rust-review",
            "postgres",
            "docker-build-strategies",
        ] {
            if global_set.contains(name) {
                reused_global_skills.push(name.to_owned());
            }
        }
    }
    if args.compose {
        for name in ["docker-compose-patterns", "docker-destructive-guardrails"] {
            if global_set.contains(name) {
                reused_global_skills.push(name.to_owned());
            }
        }
    }
    if args.terraform {
        for name in [
            "terraform-style-guide",
            "terraform-test",
            "refactor-module",
            "gcloud",
        ] {
            if global_set.contains(name) {
                reused_global_skills.push(name.to_owned());
            }
        }
    }

    reused_global_skills.sort();
    reused_global_skills.dedup();
    (skill_commands, reused_global_skills)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scaffold_preserves_enabled_safety_guard_and_loom_hooks() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();
        let mold_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        fs::create_dir_all(root.join(".agents")).expect("mkdir .agents");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{
  "pre-tool-safety-guard": {
    "enabled": true,
    "PreToolUse": []
  },
  "loom-git-guard": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [{ "type": "command", "command": "python3 git_guard.py" }]
      }
    ]
  }
}
"#,
        )
        .expect("write hooks.json");

        let args = ScaffoldArgs {
            target: root.to_path_buf(),
            name: Some("demo".to_owned()),
            topology: Topology::Single,
            stacks: vec![Stack::Rust],
            nuqs: false,
            drizzle: false,
            auth: false,
            query: false,
            rust_db: false,
            rust_cache: false,
            contracts: false,
            compose: false,
            redis: false,
            terraform: false,
            safety_hooks: false,
            no_ui_starters: false,
            force: false,
            install: false,
            skills: false,
        };
        scaffold_project(&mold_root, &args).expect("scaffold_project");

        let merged_raw = fs::read_to_string(root.join(".agents/hooks.json")).expect("read hooks");
        let merged: serde_json::Value = serde_json::from_str(&merged_raw).expect("parse hooks");
        assert!(
            merged.get("loom-git-guard").is_some(),
            "loom-git-guard must be preserved on scaffold"
        );
        assert_eq!(
            merged["pre-tool-safety-guard"]["enabled"],
            serde_json::Value::Bool(true),
            "already-enabled pre-tool-safety-guard must stay enabled when --safety-hooks is omitted"
        );
        assert!(
            merged.get("post-edit-mark-dirty").is_some()
                && merged.get("stop-verify-fast").is_some(),
            "managed Mold hooks must still be installed"
        );
    }
}
