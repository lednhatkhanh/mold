//! Deterministic polyglot scaffolder (`mold init` / `mold scaffold`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::cli::{ScaffoldArgs, Stack, Topology};
use crate::commands::check_skills::scan_skills;
use crate::commands::check_upstream::PortableBaseline;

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
        "Scaffolded Mold v2.2 project \"{project_name}\" ({topology_label} | stacks: {}{}) into {}",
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

/// Scaffolds a Mold v2.2 project deterministically.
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

    let mut written = Vec::new();
    let mut skipped = Vec::new();

    // 1. Universal Antigravity harness files (zero Node dependency!)
    copy_template(
        &init_templates.join("gitignore.tmpl"),
        &root.join(".gitignore"),
        &replacements,
        args.force,
        false,
        &mut written,
        &mut skipped,
    )?;
    let next_agents_tmpl = fs::read_to_string(init_templates.join("AGENTS.md.tmpl"))?;
    write_rendered(
        &root.join("AGENTS.md"),
        &compose_agents_md(args, &unique_stacks, &next_agents_tmpl),
        args.force,
        false,
        &mut written,
        &mut skipped,
    )?;
    copy_template(
        &init_templates.join("hooks.json.tmpl"),
        &root.join(".agents/hooks.json"),
        &replacements,
        args.force,
        false,
        &mut written,
        &mut skipped,
    )?;

    // 2. Moon monorepo configuration
    if is_monorepo {
        copy_template(
            &init_templates.join("moon/workspace.yml.tmpl"),
            &root.join(".moon/workspace.yml"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rendered(
            &root.join(".moon/toolchains.yml"),
            &build_moon_toolchains_yml(&unique_stacks, &node_version, &pnpm_version, &rust_version),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rendered(
            &root.join(".prototools"),
            &build_prototools(
                &unique_stacks,
                &moon_version,
                &node_version,
                &pnpm_version,
                &rust_version,
            ),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &init_templates.join("moon/dockerignore.tmpl"),
            &root.join(".dockerignore"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;

        if has_next {
            copy_template(
                &init_templates.join("moon/tasks-typescript.yml.tmpl"),
                &root.join(".moon/tasks/typescript.yml"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            copy_template(
                &init_templates.join("moon/tasks-nextjs.yml.tmpl"),
                &root.join(".moon/tasks/tag-nextjs.yml"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        }
        if has_rust {
            copy_template(
                &init_templates.join("moon/tasks-rust.yml.tmpl"),
                &root.join(".moon/tasks/rust.yml"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            copy_template(
                &init_templates.join("moon/tasks-rust-backend.yml.tmpl"),
                &root.join(".moon/tasks/tag-backend.yml"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        }
        if args.terraform {
            copy_template(
                &init_templates.join("moon/tasks-terraform.yml.tmpl"),
                &root.join(".moon/tasks/tag-terraform.yml"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        }
    }

    // 3. Next.js + TypeScript stack
    if has_next {
        let catalog = build_catalog(&baseline, node_major, is_monorepo, &moon_version, args);

        write_rendered(
            &root.join(".nvmrc"),
            &format!("{node_major}\n"),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &init_templates.join("oxlintrc.json.tmpl"),
            &root.join(".oxlintrc.json"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &init_templates.join("oxfmt.config.ts.tmpl"),
            &root.join("oxfmt.config.ts"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rendered(
            &root.join("knip.json"),
            &build_knip_json(is_monorepo, args.terraform, args.no_ui_starters),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &init_templates.join("lefthook.yml.tmpl"),
            &root.join("lefthook.yml"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rendered(
            &root.join("pnpm-workspace.yaml"),
            &build_pnpm_workspace_yaml(is_monorepo, &catalog),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;

        if is_monorepo {
            copy_template(
                &init_templates.join("tsconfig.base.json.tmpl"),
                &root.join("tsconfig.base.json"),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            write_rendered(
                &root.join("package.json"),
                &format!(
                    "{}\n",
                    serde_json::to_string_pretty(&build_moon_root_package_json(
                        &project_name,
                        node_major,
                        &pnpm_version
                    ))?
                ),
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            write_rendered(
                &app_root.join("package.json"),
                &format!(
                    "{}\n",
                    serde_json::to_string_pretty(&build_app_package_json(
                        &project_name,
                        args,
                        node_major,
                        &pnpm_version,
                        false
                    ))?
                ),
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            write_rendered(
                &app_root.join("moon.yml"),
                "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"typescript\"\nlayer: \"application\"\nstack: \"frontend\"\ntags:\n  - \"frontend\"\n  - \"nextjs\"\n",
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        } else {
            write_rendered(
                &root.join("package.json"),
                &format!(
                    "{}\n",
                    serde_json::to_string_pretty(&build_app_package_json(
                        &project_name,
                        args,
                        node_major,
                        &pnpm_version,
                        true
                    ))?
                ),
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        }

        for (src_rel, dest_rel) in [
            ("tsconfig.json.tmpl", "tsconfig.json"),
            ("next.config.ts.tmpl", "next.config.ts"),
            ("postcss.config.mjs.tmpl", "postcss.config.mjs"),
            ("vitest.config.ts.tmpl", "vitest.config.ts"),
            ("playwright.config.ts.tmpl", "playwright.config.ts"),
            ("e2e-home.spec.ts.tmpl", "e2e/home.spec.ts"),
            ("globals.css.tmpl", "src/app/globals.css"),
            ("src-starters/app-page.tsx", "src/app/page.tsx"),
            ("src-starters/env.d.ts", "src/env/env.d.ts"),
            ("src-starters/env-server.ts", "src/env/server.ts"),
            ("src-starters/env-client.ts", "src/env/client.ts"),
            ("src-starters/cn.ts", "src/lib/cn.ts"),
            ("src-starters/result.ts", "src/lib/result.ts"),
            ("src-starters/result.test.ts", "src/lib/result.test.ts"),
            ("src-starters/safe-action.ts", "src/lib/safe-action.ts"),
            ("src-starters/form.ts", "src/lib/form.ts"),
            ("src-starters/form.test.ts", "src/lib/form.test.ts"),
            ("src-starters/hooks-index.ts", "src/lib/hooks/index.ts"),
        ] {
            copy_template(
                &init_templates.join(src_rel),
                &app_root.join(dest_rel),
                &replacements,
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        }

        // Root layout: wire NuqsAdapter only when `nuqs` is enabled
        write_rendered(
            &app_root.join("src/app/layout.tsx"),
            &build_app_layout_tsx(&project_name, args.nuqs),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;

        if !args.no_ui_starters {
            for (src_rel, dest_rel) in [
                ("src-starters/ui/button.tsx", "src/components/ui/button.tsx"),
                (
                    "src-starters/ui/text-field.tsx",
                    "src/components/ui/text-field.tsx",
                ),
                (
                    "src-starters/ui/form/form-text-field.tsx",
                    "src/components/ui/form/form-text-field.tsx",
                ),
            ] {
                copy_template(
                    &init_templates.join(src_rel),
                    &app_root.join(dest_rel),
                    &replacements,
                    args.force,
                    false,
                    &mut written,
                    &mut skipped,
                )?;
            }
        }
    }

    // 4. Rust Axum backend stack (stateless core by default; opt-in --rust-db & --rust-cache)
    if has_rust {
        write_rendered(
            &root.join("rust-toolchain.toml"),
            &format!(
                "[toolchain]\nchannel = \"{rust_version}\"\ncomponents = [\"rustfmt\", \"clippy\"]\n"
            ),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &rust_templates.join("clippy.toml"),
            &root.join("clippy.toml"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        copy_template(
            &rust_templates.join("deny.toml"),
            &root.join("deny.toml"),
            &replacements,
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;

        if is_monorepo {
            write_rendered(
                &root.join("Cargo.toml"),
                &build_root_cargo_workspace_toml(),
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
            write_rendered(
                &rust_root.join("moon.yml"),
                "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"rust\"\nlayer: \"application\"\nstack: \"backend\"\ntags:\n  - \"backend\"\n  - \"rust\"\n\ntasks:\n  dev:\n    command: \"cargo run\"\n    preset: \"server\"\n",
                args.force,
                false,
                &mut written,
                &mut skipped,
            )?;
        } else {
            copy_template(
                &rust_templates.join("githooks/pre-commit"),
                &root.join(".githooks/pre-commit"),
                &replacements,
                args.force,
                true,
                &mut written,
                &mut skipped,
            )?;
            copy_template(
                &rust_templates.join("githooks/pre-push"),
                &root.join(".githooks/pre-push"),
                &replacements,
                args.force,
                true,
                &mut written,
                &mut skipped,
            )?;
        }

        write_rendered(
            &rust_root.join("Cargo.toml"),
            &build_rust_crate_cargo_toml(
                &rust_crate_name,
                &rust_version,
                rust_edition,
                &baseline,
                is_monorepo,
                args.rust_db,
                args.rust_cache,
            ),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rendered(
            &rust_root.join("Dockerfile"),
            &build_rust_dockerfile(&rust_version, &rust_crate_name, args.rust_db),
            args.force,
            false,
            &mut written,
            &mut skipped,
        )?;
        write_rust_sources(
            &rust_templates,
            &rust_root,
            &rust_crate_name,
            &rust_crate_ident,
            args.rust_db,
            args.rust_cache,
            &replacements,
            args.force,
            &mut written,
            &mut skipped,
        )?;
    }

    // 5. GCP Terraform infrastructure (opt-in)
    if args.terraform {
        scaffold_terraform(
            &tf_templates,
            &root,
            is_monorepo,
            &replacements,
            args.force,
            &mut written,
            &mut skipped,
        )?;
    }

    // 6. Compute Antigravity-only (-a antigravity) project skill commands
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
                "pnpm dlx skills add moonrepo/moon --skill debug-task -a antigravity -p -y"
                    .to_owned(),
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

    Ok(ScaffoldResult {
        written,
        skipped,
        skill_commands,
        reused_global_skills,
    })
}

/// Scaffolds `infra/gcp/` (shared by `mold init` and `mold add terraform`).
///
/// # Errors
///
/// Returns an error if any Terraform template cannot be read or written.
pub fn scaffold_terraform(
    tf_templates: &Path,
    root: &Path,
    is_monorepo: bool,
    replacements: &BTreeMap<&str, String>,
    force: bool,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    let tf_root = root.join("infra/gcp");
    for (src, dest, exec) in [
        ("terraform.tf.tmpl", "terraform.tf", false),
        ("providers.tf.tmpl", "providers.tf", false),
        ("variables.tf.tmpl", "variables.tf", false),
        ("locals.tf.tmpl", "locals.tf", false),
        ("main.tf.tmpl", "main.tf", false),
        ("outputs.tf.tmpl", "outputs.tf", false),
        (
            "terraform.tfvars.example.tmpl",
            "terraform.tfvars.example",
            false,
        ),
        ("scripts/setup.sh", "scripts/setup.sh", true),
        ("scripts/teardown.sh", "scripts/teardown.sh", true),
        (
            "tests/defaults_unit_test.tftest.hcl",
            "tests/defaults_unit_test.tftest.hcl",
            false,
        ),
        (
            "tests/validation_unit_test.tftest.hcl",
            "tests/validation_unit_test.tftest.hcl",
            false,
        ),
    ] {
        copy_template(
            &tf_templates.join(src),
            &tf_root.join(dest),
            replacements,
            force,
            exec,
            written,
            skipped,
        )?;
    }

    if is_monorepo {
        write_rendered(
            &tf_root.join("moon.yml"),
            "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"other\"\nlayer: \"configuration\"\nstack: \"infrastructure\"\ntags:\n  - \"infra\"\n  - \"terraform\"\ntoolchains:\n  default: \"system\"\n",
            force,
            false,
            written,
            skipped,
        )?;
    }
    Ok(())
}

/// Returns the formatted npm version spec (exact-pinned for 0.x/prerelease/unstable).
#[must_use]
pub fn pkg_version_spec(
    baseline: &PortableBaseline,
    name: &str,
    fallback: &str,
    prefer_tag: &str,
) -> String {
    let entry = baseline.packages.get(name);
    let ver = entry
        .and_then(|e| {
            e.versions
                .get(prefer_tag)
                .or_else(|| e.versions.get("latest"))
        })
        .map_or(fallback, String::as_str);
    let unstable = entry.and_then(|e| e.pinned_unstable).unwrap_or(false)
        || ver.starts_with("0.")
        || ver.contains('-');
    if unstable {
        ver.to_owned()
    } else {
        format!("^{ver}")
    }
}

/// Returns the Cargo major or `0.minor` version requirement for a crate.
#[must_use]
pub fn crate_major_minor(baseline: &PortableBaseline, name: &str, fallback: &str) -> String {
    let raw = baseline
        .crates
        .get(name)
        .and_then(|c| c.version.as_deref())
        .unwrap_or(fallback);
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.first() == Some(&"0")
        && let Some(minor) = parts.get(1)
    {
        return format!("0.{minor}");
    }
    parts.first().copied().unwrap_or(fallback).to_owned()
}

/// Renders `src/app/layout.tsx` with or without `<NuqsAdapter>`.
#[must_use]
pub fn build_app_layout_tsx(project_name: &str, with_nuqs: bool) -> String {
    if with_nuqs {
        format!(
            r#"import type {{ Metadata }} from "next";
import {{ NuqsAdapter }} from "nuqs/adapters/next/app";
import type {{ ReactNode }} from "react";
import "./globals.css";

export const metadata: Metadata = {{
  title: "{project_name}",
  description: "Built with Mold v2.2 (Next.js App Router + React Aria + Tailwind v4).",
}};

type RootLayoutProps = {{
  readonly children: ReactNode;
}};

export default function RootLayout({{ children }}: RootLayoutProps): ReactNode {{
  return (
    <html lang="en">
      <body className="min-h-screen bg-background text-foreground antialiased">
        <NuqsAdapter>{{children}}</NuqsAdapter>
      </body>
    </html>
  );
}}
"#
        )
    } else {
        format!(
            r#"import type {{ Metadata }} from "next";
import type {{ ReactNode }} from "react";
import "./globals.css";

export const metadata: Metadata = {{
  title: "{project_name}",
  description: "Built with Mold v2.2 (Next.js App Router + React Aria + Tailwind v4).",
}};

type RootLayoutProps = {{
  readonly children: ReactNode;
}};

export default function RootLayout({{ children }}: RootLayoutProps): ReactNode {{
  return (
    <html lang="en">
      <body className="min-h-screen bg-background text-foreground antialiased">{{children}}</body>
    </html>
  );
}}
"#
        )
    }
}

/// Writes Rust service sources for either stateless core or `--rust-db` / `--rust-cache`.
///
/// # Errors
///
/// Returns an error if reading templates or writing files fails.
#[allow(clippy::too_many_arguments)]
pub fn write_rust_sources(
    rust_templates: &Path,
    rust_root: &Path,
    crate_name: &str,
    crate_ident: &str,
    with_db: bool,
    with_cache: bool,
    replacements: &BTreeMap<&str, String>,
    force: bool,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    // Always written from templates
    for (src, dest) in [
        ("src/lib.rs.tmpl", "src/lib.rs"),
        ("src/domain.rs.tmpl", "src/domain.rs"),
        ("src/domain/item.rs.tmpl", "src/domain/item.rs"),
    ] {
        copy_template(
            &rust_templates.join(src),
            &rust_root.join(dest),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
    }

    if with_db && with_cache {
        for (src, dest) in [
            ("migrations/0001_init.sql", "migrations/0001_init.sql"),
            ("src/main.rs.tmpl", "src/main.rs"),
            ("src/config.rs.tmpl", "src/config.rs"),
            ("src/error.rs.tmpl", "src/error.rs"),
            ("src/openapi.rs.tmpl", "src/openapi.rs"),
            ("src/state.rs.tmpl", "src/state.rs"),
            ("src/routes.rs.tmpl", "src/routes.rs"),
            ("src/routes/health.rs.tmpl", "src/routes/health.rs"),
            ("src/routes/items.rs.tmpl", "src/routes/items.rs"),
            ("tests/api_postgres.rs.tmpl", "tests/api_postgres.rs"),
        ] {
            copy_template(
                &rust_templates.join(src),
                &rust_root.join(dest),
                replacements,
                force,
                false,
                written,
                skipped,
            )?;
        }
        return Ok(());
    }

    // Modular variants (stateless, db-only, or cache-only)
    if with_db {
        copy_template(
            &rust_templates.join("migrations/0001_init.sql"),
            &rust_root.join("migrations/0001_init.sql"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/main.rs.tmpl"),
            &rust_root.join("src/main.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/config.rs.tmpl"),
            &rust_root.join("src/config.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/error.rs.tmpl"),
            &rust_root.join("src/error.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/openapi.rs.tmpl"),
            &rust_root.join("src/openapi.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/routes.rs.tmpl"),
            &rust_root.join("src/routes.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("src/routes/health.rs.tmpl"),
            &rust_root.join("src/routes/health.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        copy_template(
            &rust_templates.join("tests/api_postgres.rs.tmpl"),
            &rust_root.join("tests/api_postgres.rs"),
            replacements,
            force,
            false,
            written,
            skipped,
        )?;
        // DB-only state & items (no moka)
        write_rendered(
            &rust_root.join("src/state.rs"),
            &build_rust_state_db_only(),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/routes/items.rs"),
            &build_rust_items_db_only(),
            force,
            false,
            written,
            skipped,
        )?;
    } else {
        // Stateless core (zero DATABASE_URL required; optional moka cache)
        write_rendered(
            &rust_root.join("src/main.rs"),
            &build_rust_main_stateless(crate_ident),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/config.rs"),
            &build_rust_config_stateless(),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/error.rs"),
            &build_rust_error_stateless(),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/state.rs"),
            &build_rust_state_stateless(with_cache),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/routes.rs"),
            "//! HTTP route handlers organized as named modules (no `mod.rs`).\n\npub mod health;\n",
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/routes/health.rs"),
            &build_rust_health_stateless(),
            force,
            false,
            written,
            skipped,
        )?;
        write_rendered(
            &rust_root.join("src/openapi.rs"),
            &build_rust_openapi_stateless(crate_name),
            force,
            false,
            written,
            skipped,
        )?;
    }

    Ok(())
}

/// Builds a Rust service `Cargo.toml` with only enabled crates.
#[must_use]
pub fn build_rust_crate_cargo_toml(
    crate_name: &str,
    rust_version: &str,
    edition: &str,
    baseline: &PortableBaseline,
    in_workspace: bool,
    with_db: bool,
    with_cache: bool,
) -> String {
    let msrv = rust_version
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".");
    let mut deps = vec![
        format!(
            "anyhow = \"{}\"",
            crate_major_minor(baseline, "anyhow", "1")
        ),
        format!(
            "axum = {{ version = \"{}\", features = [\"macros\"] }}",
            crate_major_minor(baseline, "axum", "0.8")
        ),
        format!("bon = \"{}\"", crate_major_minor(baseline, "bon", "3")),
        format!(
            "jiff = {{ version = \"{}\", features = [\"serde\"] }}",
            crate_major_minor(baseline, "jiff", "1")
        ),
        format!(
            "secrecy = \"{}\"",
            crate_major_minor(baseline, "secrecy", "0.10")
        ),
        format!(
            "serde = {{ version = \"{}\", features = [\"derive\"] }}",
            crate_major_minor(baseline, "serde", "1")
        ),
        format!(
            "serde_json = \"{}\"",
            crate_major_minor(baseline, "serde_json", "1")
        ),
        format!(
            "thiserror = \"{}\"",
            crate_major_minor(baseline, "thiserror", "2")
        ),
        format!(
            "tokio = {{ version = \"{}\", features = [\"macros\", \"net\", \"rt-multi-thread\", \"signal\"] }}",
            crate_major_minor(baseline, "tokio", "1")
        ),
        format!(
            "tower-http = {{ version = \"{}\", features = [\"catch-panic\", \"compression-gzip\", \"cors\", \"request-id\", \"timeout\", \"trace\"] }}",
            crate_major_minor(baseline, "tower-http", "0.7")
        ),
        format!(
            "tracing = \"{}\"",
            crate_major_minor(baseline, "tracing", "0.1")
        ),
        format!(
            "tracing-subscriber = {{ version = \"{}\", features = [\"env-filter\", \"json\"] }}",
            crate_major_minor(baseline, "tracing-subscriber", "0.3")
        ),
        format!(
            "utoipa = {{ version = \"{}\", features = [\"axum_extras\", \"uuid\"] }}",
            crate_major_minor(baseline, "utoipa", "6")
        ),
        format!(
            "utoipa-axum = \"{}\"",
            crate_major_minor(baseline, "utoipa-axum", "0.3")
        ),
        format!(
            "utoipa-scalar = {{ version = \"{}\", features = [\"axum\"] }}",
            crate_major_minor(baseline, "utoipa-scalar", "0.4")
        ),
        format!(
            "uuid = {{ version = \"{}\", features = [\"serde\", \"v7\"] }}",
            crate_major_minor(baseline, "uuid", "1")
        ),
    ];

    if with_db {
        deps.push(format!(
            "jiff-sqlx = {{ version = \"{}\", features = [\"postgres\"] }}",
            crate_major_minor(baseline, "jiff-sqlx", "1")
        ));
        deps.push(format!(
            "sqlx = {{ version = \"{}\", default-features = false, features = [\"runtime-tokio\", \"tls-rustls\", \"postgres\", \"migrate\", \"macros\", \"uuid\"] }}",
            crate_major_minor(baseline, "sqlx", "0.9")
        ));
    }
    if with_cache {
        deps.push(format!(
            "moka = {{ version = \"{}\", features = [\"future\"] }}",
            crate_major_minor(baseline, "moka", "0.12")
        ));
    }
    deps.sort();

    let mut dev_deps = vec![
        format!(
            "http-body-util = \"{}\"",
            crate_major_minor(baseline, "http-body-util", "0.1")
        ),
        format!(
            "tower = {{ version = \"{}\", features = [\"util\"] }}",
            crate_major_minor(baseline, "tower", "0.5")
        ),
    ];
    if with_db {
        dev_deps.push(format!(
            "testcontainers-modules = {{ version = \"{}\", features = [\"postgres\"] }}",
            crate_major_minor(baseline, "testcontainers-modules", "0.16")
        ));
    }
    dev_deps.sort();

    let lints = if in_workspace {
        "[lints]\nworkspace = true".to_owned()
    } else {
        build_rust_lints_block("lints")
    };

    format!(
        "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"{edition}\"\nrust-version = \"{msrv}\"\npublish = false\n\n[dependencies]\n{}\n\n[dev-dependencies]\n{}\n\n{lints}\n",
        deps.join("\n"),
        dev_deps.join("\n")
    )
}

fn build_rust_dockerfile(rust_version: &str, crate_name: &str, with_db: bool) -> String {
    let copy_migrations = if with_db {
        "COPY migrations ./migrations\n"
    } else {
        ""
    };
    format!(
        "# syntax=docker/dockerfile:1\n\nFROM rust:{rust_version}-slim-bookworm AS builder\nWORKDIR /app\n\nCOPY Cargo.toml Cargo.lock* ./\n{copy_migrations}COPY src ./src\n\nRUN --mount=type=cache,target=/usr/local/cargo/registry \\\n    --mount=type=cache,target=/app/target \\\n    cargo build --release --locked 2>/dev/null || cargo build --release && \\\n    cp /app/target/release/{crate_name} /usr/local/bin/app\n\nFROM gcr.io/distroless/cc-debian12:nonroot\nWORKDIR /app\nCOPY --from=builder /usr/local/bin/app /usr/local/bin/app\n\nENV PORT=8080\nEXPOSE 8080\n\nENTRYPOINT [\"/usr/local/bin/app\"]\n"
    )
}

fn build_rust_lints_block(prefix: &str) -> String {
    format!(
        "[{prefix}.rust]\nunsafe_code = \"forbid\"\nunsafe_op_in_unsafe_fn = \"deny\"\n\n[{prefix}.clippy]\nmod_module_files = \"deny\"\nunwrap_used = \"deny\"\ndbg_macro = \"deny\"\ntodo = \"deny\"\nprint_stdout = \"deny\"\nprint_stderr = \"deny\""
    )
}

fn build_root_cargo_workspace_toml() -> String {
    format!(
        "[workspace]\nresolver = \"3\"\nmembers = [\"services/api\"]\n\n{}\n",
        build_rust_lints_block("workspace.lints")
    )
}

fn build_catalog(
    baseline: &PortableBaseline,
    node_major: u32,
    is_monorepo: bool,
    moon_version: &str,
    args: &ScaffoldArgs,
) -> BTreeMap<String, String> {
    let mut catalog = BTreeMap::new();
    let entries: [(&str, &str, &str); 27] = [
        ("@axe-core/playwright", "4.10.2", "latest"),
        ("@playwright/test", "1.66.1", "latest"),
        ("@shadcn/lint", "0.2.5", "latest"),
        ("@tailwindcss/postcss", "4.3.5", "latest"),
        ("@tanstack/react-form", "1.33.6", "latest"),
        ("cn", "0.5.2", "latest"),
        ("es-toolkit", "1.54.0", "latest"),
        ("foxact", "0.3.14", "latest"),
        ("knip", "6.57.0", "latest"),
        ("lefthook", "2.3.3", "latest"),
        ("next", "16.5.3", "latest"),
        ("next-safe-action", "8.7.4", "latest"),
        ("oxfmt", "0.84.0", "latest"),
        ("oxlint", "1.99.0", "latest"),
        ("oxlint-tsgolint", "7.1.2000", "latest"),
        ("react", "19.3.1", "latest"),
        ("react-aria", "3.54.0", "latest"),
        ("react-aria-components", "1.23.0", "latest"),
        ("react-dom", "19.3.1", "latest"),
        ("tailwindcss", "4.3.5", "latest"),
        ("typescript", "7.1.2", "latest"),
        ("vitest", "5.1.2", "latest"),
        ("zod", "4.6.7", "latest"),
        ("@types/react", "19.0.0", "latest"),
        ("@types/react-dom", "19.0.0", "latest"),
        ("server-only", "0.0.1", "latest"),
        ("@types/node", "26.0.0", "latest"),
    ];
    for (name, fallback, tag) in entries {
        if name == "@types/node" {
            catalog.insert(name.to_owned(), format!("^{node_major}.0.0"));
        } else if name == "@tailwindcss/postcss" {
            catalog.insert(
                name.to_owned(),
                pkg_version_spec(baseline, "tailwindcss", fallback, tag),
            );
        } else {
            catalog.insert(
                name.to_owned(),
                pkg_version_spec(baseline, name, fallback, tag),
            );
        }
    }

    if args.nuqs {
        catalog.insert(
            "nuqs".to_owned(),
            pkg_version_spec(baseline, "nuqs", "2.10.3", "latest"),
        );
    }
    if is_monorepo {
        catalog.insert(
            "@moonrepo/cli".to_owned(),
            pkg_version_spec(baseline, "@moonrepo/cli", moon_version, "latest"),
        );
    }
    if args.query {
        catalog.insert(
            "@tanstack/react-query".to_owned(),
            pkg_version_spec(baseline, "@tanstack/react-query", "5.108.9", "latest"),
        );
    }
    if args.drizzle {
        catalog.insert(
            "drizzle-orm".to_owned(),
            pkg_version_spec(baseline, "drizzle-orm", "1.0.0-rc.6", "rc"),
        );
        catalog.insert(
            "drizzle-kit".to_owned(),
            pkg_version_spec(baseline, "drizzle-kit", "1.0.0-rc.6", "rc"),
        );
    }
    if args.auth {
        catalog.insert(
            "better-auth".to_owned(),
            pkg_version_spec(baseline, "better-auth", "1.7.31", "latest"),
        );
    }

    catalog
}

fn build_knip_json(is_monorepo: bool, has_terraform: bool, no_ui_starters: bool) -> String {
    let mut app_ignore_deps = vec!["@tanstack/react-form", "es-toolkit", "react-aria"];
    if !is_monorepo {
        app_ignore_deps.push("lefthook");
    }
    if no_ui_starters {
        app_ignore_deps.push("cn");
        app_ignore_deps.push("react-aria-components");
    }
    app_ignore_deps.sort_unstable();

    let entry = json!([
        "src/env/{server,client}.ts",
        "src/lib/{cn,form,result,safe-action}.ts",
        "src/lib/hooks/index.ts",
        "src/components/ui/**/*.{ts,tsx}"
    ]);
    let project = json!(["src/**/*.{ts,tsx,css}", "e2e/**/*.ts"]);

    let val = if is_monorepo {
        let mut ignore_binaries = vec!["noop", "next", "playwright", "vitest"];
        if has_terraform {
            ignore_binaries.push("terraform");
        }
        json!({
            "$schema": "https://unpkg.com/knip@6/schema.json",
            "workspaces": {
                ".": {
                    "ignoreBinaries": ignore_binaries
                },
                "apps/web": {
                    "entry": entry,
                    "project": project,
                    "ignoreDependencies": app_ignore_deps
                }
            }
        })
    } else {
        json!({
            "$schema": "https://unpkg.com/knip@6/schema.json",
            "entry": entry,
            "project": project,
            "ignoreDependencies": app_ignore_deps
        })
    };
    format!(
        "{}\n",
        serde_json::to_string_pretty(&val).unwrap_or_default()
    )
}

fn build_pnpm_workspace_yaml(is_monorepo: bool, catalog: &BTreeMap<String, String>) -> String {
    let mut lines = Vec::new();
    if is_monorepo {
        lines.extend([
            "packages:".to_owned(),
            "  - \"apps/*\"".to_owned(),
            "  - \"packages/*\"".to_owned(),
            String::new(),
        ]);
    }
    lines.extend([
        "# Supply-chain protection (minutes): wait 24h before adopting brand-new releases"
            .to_owned(),
        "minimumReleaseAge: 1440".to_owned(),
        String::new(),
        "# Explicit lifecycle-script allowlist (block everything else by default)".to_owned(),
        "allowBuilds:".to_owned(),
        "  lefthook: true".to_owned(),
        "  sharp: true".to_owned(),
        "  \"@parcel/watcher\": true".to_owned(),
        String::new(),
        "# pnpm 12 native skills: configure `skills.dirs: [\".agents/skills\"]` globally in"
            .to_owned(),
        "# ~/.config/pnpm/config.yaml, then approve per-project with `pnpm approve <pkg>`."
            .to_owned(),
        String::new(),
        "# Centralized dependency catalog (unstable 0.x / beta / rc packages are exact-pinned)"
            .to_owned(),
        "catalog:".to_owned(),
    ]);
    for (k, v) in catalog {
        let formatted_key = if k.contains('@') || k.contains('/') || k.contains(':') {
            format!("\"{k}\"")
        } else {
            k.clone()
        };
        lines.push(format!("  {formatted_key}: \"{v}\""));
    }
    format!("{}\n", lines.join("\n"))
}

fn build_app_package_json(
    project_name: &str,
    args: &ScaffoldArgs,
    node_major: u32,
    pnpm_version: &str,
    is_root_single: bool,
) -> Value {
    let mut deps = BTreeMap::new();
    for dep in [
        "@tanstack/react-form",
        "cn",
        "es-toolkit",
        "foxact",
        "next",
        "next-safe-action",
        "react",
        "react-aria",
        "react-aria-components",
        "react-dom",
        "server-only",
        "zod",
    ] {
        deps.insert(dep, "catalog:");
    }
    if args.nuqs {
        deps.insert("nuqs", "catalog:");
    }
    if args.query {
        deps.insert("@tanstack/react-query", "catalog:");
    }
    if args.drizzle {
        deps.insert("drizzle-orm", "catalog:");
    }
    if args.auth {
        deps.insert("better-auth", "catalog:");
    }

    let mut dev_deps = BTreeMap::new();
    for dep in [
        "@axe-core/playwright",
        "@playwright/test",
        "@tailwindcss/postcss",
        "@types/node",
        "@types/react",
        "@types/react-dom",
        "tailwindcss",
        "typescript",
        "vitest",
    ] {
        dev_deps.insert(dep, "catalog:");
    }
    if is_root_single {
        for dep in [
            "@shadcn/lint",
            "knip",
            "lefthook",
            "oxfmt",
            "oxlint",
            "oxlint-tsgolint",
        ] {
            dev_deps.insert(dep, "catalog:");
        }
    }
    if args.drizzle {
        dev_deps.insert("drizzle-kit", "catalog:");
    }

    let mut scripts = Map::new();
    scripts.insert("dev".to_owned(), json!("next dev --turbopack"));
    scripts.insert("build".to_owned(), json!("next build"));
    scripts.insert("start".to_owned(), json!("next start"));
    scripts.insert("typecheck".to_owned(), json!("tsc --noEmit"));
    if is_root_single {
        scripts.insert(
            "lint".to_owned(),
            json!("oxlint --type-aware --deny-warnings --format=agent"),
        );
        scripts.insert("format".to_owned(), json!("oxfmt"));
        scripts.insert("format:check".to_owned(), json!("oxfmt --check"));
    }
    scripts.insert("test".to_owned(), json!("vitest run --passWithNoTests"));
    scripts.insert(
        "test:changed".to_owned(),
        json!("git rev-parse --verify HEAD >/dev/null 2>&1 && vitest run --changed --passWithNoTests || vitest run --passWithNoTests"),
    );
    scripts.insert("e2e".to_owned(), json!("playwright test"));
    if is_root_single {
        scripts.insert(
            "verify:fast".to_owned(),
            json!("pnpm format:check && pnpm typecheck && pnpm lint && pnpm test:changed"),
        );
        scripts.insert(
            "verify".to_owned(),
            json!("pnpm format:check && pnpm typecheck && pnpm lint && pnpm exec knip && pnpm test && pnpm build && pnpm e2e"),
        );
    }
    if args.drizzle {
        scripts.insert("db:generate".to_owned(), json!("drizzle-kit generate"));
        scripts.insert("db:migrate".to_owned(), json!("drizzle-kit migrate"));
    }

    let mut root = Map::new();
    root.insert(
        "name".to_owned(),
        json!(if is_root_single {
            project_name.to_owned()
        } else {
            format!("@{project_name}/web")
        }),
    );
    root.insert("private".to_owned(), json!(true));
    root.insert("type".to_owned(), json!("module"));
    if is_root_single {
        root.insert(
            "engines".to_owned(),
            json!({ "node": format!(">={node_major}") }),
        );
        root.insert(
            "packageManager".to_owned(),
            json!(format!("pnpm@{pnpm_version}")),
        );
    }
    root.insert("imports".to_owned(), json!({ "#/*": "./src/*" }));
    root.insert("scripts".to_owned(), Value::Object(scripts));
    root.insert("dependencies".to_owned(), json!(deps));
    root.insert("devDependencies".to_owned(), json!(dev_deps));
    Value::Object(root)
}

fn build_moon_root_package_json(project_name: &str, node_major: u32, pnpm_version: &str) -> Value {
    json!({
        "name": project_name,
        "private": true,
        "type": "module",
        "engines": { "node": format!(">={node_major}") },
        "packageManager": format!("pnpm@{pnpm_version}"),
        "scripts": {
            "dev": "moon run :dev",
            "build": "moon run :build",
            "typecheck": "moon run :typecheck",
            "lint": "moon run :lint",
            "format": "moon run :format",
            "format:check": "moon run :format-check",
            "test": "moon run :test",
            "test:changed": "moon run :test-changed --affected",
            "e2e": "moon run :e2e",
            "verify:fast": "moon run :verify-fast",
            "verify": "moon run :format-check :typecheck :lint :knip :test :build"
        },
        "devDependencies": {
            "@moonrepo/cli": "catalog:",
            "@shadcn/lint": "catalog:",
            "knip": "catalog:",
            "lefthook": "catalog:",
            "oxfmt": "catalog:",
            "oxlint": "catalog:",
            "oxlint-tsgolint": "catalog:",
            "typescript": "catalog:"
        }
    })
}

/// Renders `.moon/toolchains.yml` formatted to match `oxfmt`.
#[must_use]
pub fn build_moon_toolchains_yml(
    stacks: &[Stack],
    node_version: &str,
    pnpm_version: &str,
    rust_version: &str,
) -> String {
    let mut sections = vec![
        "# yaml-language-server: $schema=./cache/schemas/toolchains.json\n$schema: \"./cache/schemas/toolchains.json\"".to_owned(),
    ];
    if stacks.contains(&Stack::Nextjs) {
        sections.push(format!(
            "javascript:\n  packageManager: \"pnpm\"\n  dedupeOnLockfileChange: true\n  inferTasksFromScripts: false\n  syncPackageManagerField: true\n\nnode:\n  version: \"{node_version}\"\n\npnpm:\n  version: \"{pnpm_version}\""
        ));
    }
    if stacks.contains(&Stack::Rust) {
        sections.push(format!(
            "rust:\n  version: \"{rust_version}\"\n  syncToolchainConfig: true\n  addMsrvConstraint: true\n  components:\n    - \"rustfmt\"\n    - \"clippy\""
        ));
    }
    format!("{}\n", sections.join("\n\n"))
}

/// Renders `.prototools` for active stacks.
#[must_use]
pub fn build_prototools(
    stacks: &[Stack],
    moon_version: &str,
    node_version: &str,
    pnpm_version: &str,
    rust_version: &str,
) -> String {
    let mut lines = vec![format!("moon = \"{moon_version}\"")];
    if stacks.contains(&Stack::Nextjs) {
        lines.push(format!("node = \"{node_version}\""));
        lines.push(format!("pnpm = \"{pnpm_version}\""));
    }
    if stacks.contains(&Stack::Rust) {
        lines.push(format!("rust = \"{rust_version}\""));
    }
    format!("{}\n", lines.join("\n"))
}

fn compose_agents_md(args: &ScaffoldArgs, stacks: &[Stack], nextjs_template: &str) -> String {
    let has_next = stacks.contains(&Stack::Nextjs);
    let has_rust = stacks.contains(&Stack::Rust);
    let has_moon = args.topology == Topology::Monorepo;

    let mut stack_labels = Vec::new();
    if has_moon {
        stack_labels.push("Moon monorepo");
    }
    if has_next {
        stack_labels.push("Next.js App Router + TypeScript");
    }
    if has_rust {
        stack_labels.push("Rust (Axum + Tokio + Utoipa + Jiff + Bon)");
    }
    if args.terraform {
        stack_labels.push("GCP Terraform (setup + teardown)");
    }

    let mut sections = vec![
        "# Project Guidelines (Mold v2.2)".to_owned(),
        String::new(),
        format!(
            "This project follows **Mold v2.2** standards ({}).",
            stack_labels.join(" · ")
        ),
    ];

    if has_moon {
        sections.push(
            "\n## Monorepo Orchestration (Moon)\n- Task runner: **Moon** (`.moon/workspace.yml`, `.moon/toolchains.yml`, `.moon/tasks/*.yml`). Never introduce Turborepo.\n- Fast inner loop: `moon run :verify-fast --affected`\n- Full verification: `moon run :verify-fast` and `moon run :build :test`\n- Inspect resolved config: `moon project <id> --json`, `moon task <project>:<task> --json`, `moon query affected`\n- Respect `.moon/workspace.yml` tag boundaries (`frontend`, `backend`, `infra`).".to_owned(),
        );
    }

    if has_next {
        let body = nextjs_template
            .lines()
            .skip_while(|l| {
                l.starts_with('#') || l.starts_with("This project follows") || l.trim().is_empty()
            })
            .collect::<Vec<_>>()
            .join("\n");
        sections.push(format!("\n{body}"));
    }

    if has_rust {
        let fast_cmd = if has_moon {
            "moon run api:verify-fast"
        } else {
            "cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --lib --bins"
        };
        let test_cmd = if has_moon {
            "moon run api:test"
        } else {
            "cargo test --all-targets"
        };
        let mut rust_sec = format!(
            "\n## Rust Backend Standards\n- **Edition & layout:** Latest Rust edition (`2024`). Use **named module files** (`src/routes.rs` + `src/routes/health.rs`) — `mod.rs` is banned via `clippy::mod_module_files = \"deny\"`.\n- **Commands:**\n  - Fast check: `{fast_cmd}`\n  - Full tests: `{test_cmd}`\n- **Core crates:** `axum`, `tokio`, `tower-http`, `jiff` (never `chrono` or `time`), `utoipa` + `utoipa-axum` + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json`), `bon`, `thiserror`, `anyhow`, `tracing`, `secrecy`, `uuid` v7."
        );
        if args.rust_db {
            rust_sec.push_str("\n- **Database:** `sqlx` (`tls-rustls` + `postgres` + `migrate`) + `jiff-sqlx` + `testcontainers-modules` Postgres integration tests.");
        }
        if args.rust_cache {
            rust_sec.push_str(
                "\n- **Cache:** `moka::future::Cache` in `AppState` with explicit capacity & TTL.",
            );
        }
        rust_sec.push_str("\n- **Lint & safety hygiene:** Zero `unwrap()` outside tests, zero `print!`/`dbg!`/`todo!` in app code, `unsafe_code = \"forbid\"`, and `cargo deny check` via `deny.toml` (wired into Moon `backend` `:verify-fast`). Reuse global `rust-best-practices` and `rust-review` skills.");
        if has_moon {
            rust_sec.push_str("\n- **Multi-crate workspaces (`crates/*`):** Tag library crates `layer: \"library\"` + `tags: [\"shared-rust\"]` and runnable services `layer: \"application\"` + `tags: [\"backend\"]` (`.moon/tasks/rust.yml` uses `mutex: \"cargo-target\"` and auto-prefers `cargo-nextest` when installed).");
        }
        sections.push(rust_sec);
    }

    if args.terraform {
        sections.push(
            "\n## GCP Terraform (`infra/gcp/`)\n- Follow global `terraform-style-guide`, `terraform-test`, and `gcloud` skills.\n- Offline unit tests: `terraform init -backend=false && terraform validate && terraform test` (uses `mock_provider \"google\" {}` — zero GCP credentials needed).\n- **Setup & Teardown:** Use `infra/gcp/scripts/setup.sh` and two-phase `infra/gcp/scripts/teardown.sh`.\n- **Guardrails:** Never commit `*.tfstate*`, `*.tfplan`, or real `terraform.tfvars`. Keep `disable_on_destroy = false` on `google_project_service`. Never run `terraform apply` or `teardown.sh` without explicit user approval.".to_owned(),
        );
    }

    // Progressive mid-project capability escalation table
    sections.push(
        "\n## Progressive Capability Escalation (Mold)\nWhen a new feature requires an opt-in capability not yet wired into this repo, confirm briefly and run `~/.gemini/config/plugins/mold/bin/mold add <capability> --target . --install` instead of hand-assembling boilerplate:\n- `nuqs` — URL search-param state (`NuqsAdapter`)\n- `drizzle` / `auth` / `query` — Next.js Postgres ORM, Better Auth, TanStack Query v5\n- `rust-db` / `rust-cache` — Rust `sqlx` + `jiff-sqlx` + Testcontainers Postgres / `moka` cache\n- `terraform` — GCP Cloud Run v2 + optional Cloud SQL (`infra/gcp/`)".to_owned(),
    );

    if !has_next {
        sections.push(
            "\n## Ask vs. Decide\n- **Decide autonomously:** Changes within task scope, focused unit/Testcontainers tests, running format/clippy/validate/mock tests, local refactors.\n- **Ask first:** New crates/dependencies (`mold add ...`), destructive SQL migrations, breaking OpenAPI changes, `terraform apply` / `teardown.sh`, or weakening test assertions.".to_owned(),
        );
    }

    format!("{}\n", sections.join("\n"))
}

fn build_rust_main_stateless(crate_ident: &str) -> String {
    format!(
        r#"//! Application entrypoint with structured tracing and graceful shutdown.

use anyhow::Context;
use {crate_ident}::config::AppConfig;
use {crate_ident}::state::AppState;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> anyhow::Result<()> {{
    init_tracing();

    let config = AppConfig::from_env().context("loading application configuration")?;
    let addr = config.socket_addr();

    let state = AppState::builder().build();
    let app = {crate_ident}::build_router(state);

    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding TCP listener on {{addr}}"))?;

    tracing::info!(%addr, "listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("running HTTP server")?;

    Ok(())
}}

fn init_tracing() {{
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info"));

    let json_logs = std::env::var("LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false);

    if json_logs {{
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json())
            .init();
    }} else {{
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .init();
    }}
}}

async fn shutdown_signal() {{
    let ctrl_c = async {{
        if let Err(err) = tokio::signal::ctrl_c().await {{
            tracing::error!(error = %err, "failed to install Ctrl+C handler");
        }}
    }};

    #[cfg(unix)]
    let terminate = async {{
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {{
            Ok(mut stream) => {{
                stream.recv().await;
            }}
            Err(err) => {{
                tracing::error!(error = %err, "failed to install SIGTERM handler");
            }}
        }}
    }};

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {{
        () = ctrl_c => {{}},
        () = terminate => {{}},
    }}

    tracing::info!("shutdown signal received");
}}
"#
    )
}

fn build_rust_config_stateless() -> String {
    r#"//! Application configuration parsed from environment variables.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use bon::Builder;
use thiserror::Error;

/// Default port aligned with Cloud Run's `PORT` contract.
const DEFAULT_PORT: u16 = 8080;

/// Configuration loading errors.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// An environment variable could not be parsed into the target type.
    #[error("invalid environment variable `{name}`: {reason}")]
    Invalid {
        /// Environment variable name.
        name: &'static str,
        /// Parse failure detail.
        reason: String,
    },
}

/// Runtime configuration for the service.
#[derive(Debug, Clone, Builder)]
pub struct AppConfig {
    /// Interface to bind the HTTP listener to.
    #[builder(default = IpAddr::V4(Ipv4Addr::UNSPECIFIED))]
    pub host: IpAddr,

    /// Port to bind the HTTP listener to.
    #[builder(default = DEFAULT_PORT)]
    pub port: u16,
}

impl AppConfig {
    /// Loads and validates configuration from process environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when an environment variable is malformed.
    pub fn from_env() -> Result<Self, ConfigError> {
        let port = match std::env::var("PORT") {
            Ok(raw) => raw.parse::<u16>().map_err(|err| ConfigError::Invalid {
                name: "PORT",
                reason: err.to_string(),
            })?,
            Err(_) => DEFAULT_PORT,
        };

        Ok(Self::builder().port(port).build())
    }

    /// Returns the resolved [`SocketAddr`] for the HTTP server.
    #[must_use]
    pub const fn socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_applies_cloud_run_defaults() {
        let cfg = AppConfig::builder().build();
        assert_eq!(cfg.port, 8080);
        assert_eq!(cfg.socket_addr(), SocketAddr::from(([0, 0, 0, 0], 8080)));
    }
}
"#
    .to_owned()
}

fn build_rust_error_stateless() -> String {
    r#"//! Typed application errors mapped to HTTP Problem Details responses.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

/// RFC 9457-style error response payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    /// Machine-readable error code.
    pub code: &'static str,
    /// Human-readable error summary.
    pub message: String,
}

/// Application error type for HTTP handlers and domain operations.
#[derive(Debug, Error)]
pub enum AppError {
    /// Input validation failure (HTTP 400).
    #[error("{0}")]
    Validation(String),

    /// Requested resource was not found (HTTP 404).
    #[error("{0}")]
    NotFound(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Validation(msg) => (StatusCode::BAD_REQUEST, "VALIDATION_ERROR", msg),
            Self::NotFound(msg) => (StatusCode::NOT_FOUND, "NOT_FOUND", msg),
        };

        (status, Json(ErrorResponse { code, message })).into_response()
    }
}
"#
    .to_owned()
}

fn build_rust_state_stateless(with_cache: bool) -> String {
    if with_cache {
        r#"//! Shared application state holding a `moka` async in-memory cache.

use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use uuid::Uuid;

use crate::domain::item::Item;

const DEFAULT_CACHE_CAPACITY: u64 = 10_000;
const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(60);

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

#[derive(Debug)]
struct AppStateInner {
    item_cache: Cache<Uuid, Item>,
}

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`] with a `moka` async cache.
    #[builder]
    #[must_use]
    pub fn new(
        #[builder(default = DEFAULT_CACHE_CAPACITY)] cache_capacity: u64,
        #[builder(default = DEFAULT_CACHE_TTL)] cache_ttl: Duration,
    ) -> Self {
        let item_cache = Cache::builder()
            .max_capacity(cache_capacity)
            .time_to_live(cache_ttl)
            .build();
        Self {
            inner: Arc::new(AppStateInner { item_cache }),
        }
    }

    /// Returns a reference to the `moka` async item cache.
    #[must_use]
    pub fn item_cache(&self) -> &Cache<Uuid, Item> {
        &self.inner.item_cache
    }
}
"#
        .to_owned()
    } else {
        r#"//! Shared application state passed to Axum handlers.

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone, Default)]
pub struct AppState;

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`].
    #[builder]
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}
"#
        .to_owned()
    }
}

fn build_rust_state_db_only() -> String {
    r#"//! Shared application state holding the PostgreSQL connection pool.

use std::sync::Arc;

use sqlx::PgPool;

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

#[derive(Debug)]
struct AppStateInner {
    db: PgPool,
}

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`] with a PostgreSQL pool.
    #[builder]
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self {
            inner: Arc::new(AppStateInner { db }),
        }
    }

    /// Returns a reference to the PostgreSQL connection pool.
    #[must_use]
    pub fn db(&self) -> &PgPool {
        &self.inner.db
    }
}
"#
    .to_owned()
}

fn build_rust_items_db_only() -> String {
    r#"//! Example CRUD handlers demonstrating `sqlx`, `jiff_sqlx`, `bon`, and `utoipa`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use jiff_sqlx::ToSqlx;
use sqlx::FromRow;
use uuid::Uuid;

use crate::domain::item::{CreateItemRequest, Item};
use crate::error::{AppError, ErrorResponse};
use crate::state::AppState;

#[derive(Debug, FromRow)]
struct ItemRow {
    id: Uuid,
    title: String,
    created_at: jiff_sqlx::Timestamp,
}

impl From<ItemRow> for Item {
    fn from(row: ItemRow) -> Self {
        Self::builder()
            .id(row.id)
            .title(row.title)
            .created_at(row.created_at.to_jiff())
            .build()
    }
}

/// Creates a new item in PostgreSQL (`POST /v1/items`).
#[utoipa::path(
    post,
    path = "/v1/items",
    tag = "items",
    request_body = CreateItemRequest,
    responses(
        (status = 201, description = "Item created", body = Item),
        (status = 400, description = "Validation error", body = ErrorResponse)
    )
)]
pub async fn create_item(
    State(state): State<AppState>,
    Json(payload): Json<CreateItemRequest>,
) -> Result<(StatusCode, Json<Item>), AppError> {
    let title = payload.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(AppError::Validation(
            "title must be between 1 and 200 characters".to_owned(),
        ));
    }

    let item = Item::builder().title(title).build();

    sqlx::query("INSERT INTO items (id, title, created_at) VALUES ($1, $2, $3)")
        .bind(item.id)
        .bind(&item.title)
        .bind(item.created_at.to_sqlx())
        .execute(state.db())
        .await?;

    Ok((StatusCode::CREATED, Json(item)))
}

/// Lists up to 50 recent items (`GET /v1/items`).
#[utoipa::path(
    get,
    path = "/v1/items",
    tag = "items",
    responses(
        (status = 200, description = "Recent items", body = [Item])
    )
)]
pub async fn list_items(State(state): State<AppState>) -> Result<Json<Vec<Item>>, AppError> {
    let rows = sqlx::query_as::<_, ItemRow>(
        "SELECT id, title, created_at FROM items ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(state.db())
    .await?;

    let items = rows.into_iter().map(Item::from).collect();
    Ok(Json(items))
}

/// Fetches a single item by ID (`GET /v1/items/{id}`).
#[utoipa::path(
    get,
    path = "/v1/items/{id}",
    tag = "items",
    params(
        ("id" = Uuid, Path, description = "Item UUID")
    ),
    responses(
        (status = 200, description = "Item found", body = Item),
        (status = 404, description = "Item not found", body = ErrorResponse)
    )
)]
pub async fn get_item(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Item>, AppError> {
    let row = sqlx::query_as::<_, ItemRow>("SELECT id, title, created_at FROM items WHERE id = $1")
        .bind(id)
        .fetch_optional(state.db())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;

    Ok(Json(Item::from(row)))
}
"#
    .to_owned()
}

fn build_rust_health_stateless() -> String {
    r#"//! Liveness and readiness endpoints (`/livez`, `/readyz`).

use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

/// Health probe response body.
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Service status indicator (`ok`).
    pub status: &'static str,
}

/// Liveness probe (`GET /livez`).
#[utoipa::path(
    get,
    path = "/livez",
    tag = "health",
    responses(
        (status = 200, description = "Process is alive", body = HealthResponse)
    )
)]
pub async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// Readiness probe (`GET /readyz`).
#[utoipa::path(
    get,
    path = "/readyz",
    tag = "health",
    responses(
        (status = 200, description = "Service is ready", body = HealthResponse)
    )
)]
pub async fn readiness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}
"#
    .to_owned()
}

fn build_rust_openapi_stateless(crate_name: &str) -> String {
    format!(
        r#"//! OpenAPI assembly (`utoipa` + `utoipa-axum` + `utoipa-scalar`).

use axum::Router;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{{Scalar, Servable}};

use crate::routes::health;
use crate::state::AppState;

/// Root OpenAPI specification assembled from registered Axum routes.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "{crate_name} API",
        version = "0.1.0"
    ),
    tags(
        (name = "health", description = "Liveness and readiness probes")
    )
)]
pub struct ApiDoc;

/// Builds the Axum router with automatic OpenAPI registration and Scalar UI at `/docs`.
pub fn router(state: AppState) -> Router {{
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::liveness))
        .routes(routes!(health::readiness))
        .with_state(state)
        .split_for_parts();

    let openapi_json = api.clone();
    router
        .route(
            "/api-docs/openapi.json",
            axum::routing::get(move || {{
                let spec = openapi_json.clone();
                async move {{ axum::Json(spec) }}
            }}),
        )
        .merge(Scalar::with_url("/docs", api))
}}
"#
    )
}

/// Resolves a kebab-case project name from explicit override or target directory basename.
#[must_use]
pub fn resolve_project_name(target: &Path, explicit: Option<&str>) -> String {
    let raw = explicit
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            target
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "mold-app".to_owned());
    let mut safe = String::new();
    let mut prev_dash = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            safe.push(ch);
            prev_dash = false;
        } else if !prev_dash && !safe.is_empty() {
            safe.push('-');
            prev_dash = true;
        }
    }
    let trimmed = safe.trim_matches('-');
    if trimmed.is_empty() {
        "mold-app".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Copies a template file, applies token replacements, and optionally marks executable.
///
/// # Errors
///
/// Returns an error if reading or writing fails.
pub fn copy_template(
    src: &Path,
    dest: &Path,
    replacements: &BTreeMap<&str, String>,
    force: bool,
    executable: bool,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut content =
        fs::read_to_string(src).with_context(|| format!("reading template {}", src.display()))?;
    for (token, value) in replacements {
        content = content.replace(token, value);
    }
    write_rendered(dest, &content, force, executable, written, skipped)
}

/// Writes `content` to `dest`, skipping if it already exists unless `force` is true.
///
/// # Errors
///
/// Returns an error if creating directories, writing, or setting permissions fails.
pub fn write_rendered(
    dest: &Path,
    content: &str,
    force: bool,
    executable: bool,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    if !force && dest.exists() {
        skipped.push(dest.to_path_buf());
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, content)?;
    if executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dest, fs::Permissions::from_mode(0o755))?;
        }
    }
    written.push(dest.to_path_buf());
    Ok(())
}

pub(crate) fn detect_pnpm_version(fallback: &str) -> String {
    Command::new("pnpm")
        .arg("-v")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

pub(crate) fn detect_node_major(fallback: u32) -> u32 {
    Command::new("node")
        .arg("-v")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.trim()
                .trim_start_matches('v')
                .split('.')
                .next()
                .and_then(|m| m.parse::<u32>().ok())
        })
        .filter(|&m| m >= 20)
        .unwrap_or(fallback)
}

pub(crate) fn detect_rust_version(fallback: &str) -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            Regex::new(r"rustc\s+([0-9]+\.[0-9]+\.[0-9]+)")
                .ok()?
                .captures(&s)?
                .get(1)
                .map(|m| m.as_str().to_owned())
        })
        .unwrap_or_else(|| fallback.to_owned())
}
