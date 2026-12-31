//! Incremental capability promoter (`mold add <capability...>`).
//!
//! Lets Antigravity promote opt-in capabilities (`nuqs`, `drizzle`, `auth`, `query`,
//! `rust-db`, `rust-cache`, `terraform`) cleanly mid-project without hand-editing versions.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::cli::{AddArgs, Capability};
use crate::commands::check_skills::scan_skills;
use crate::commands::check_upstream::PortableBaseline;
use crate::commands::scaffold::{
    FileMode, RustScaffoldSpec, TemplateWriter, WriteMode, build_app_layout_tsx,
    build_rust_crate_cargo_toml, merge_managed_hooks, pkg_version_spec, resolve_project_name,
    resolve_rust_api_target, scaffold_compose, scaffold_contracts, scaffold_terraform,
    set_safety_guard_enabled, write_rust_sources,
};

/// Runs `mold add <capabilities...>`.
///
/// # Errors
///
/// Returns an error if the target project lacks the required base stack or file edits fail.
pub fn run(mold_root: &Path, args: &AddArgs) -> Result<()> {
    let root = fs::canonicalize(&args.target).unwrap_or_else(|_| args.target.clone());
    let baseline: PortableBaseline = serde_json::from_str(
        &fs::read_to_string(mold_root.join("baseline.json")).context("reading baseline.json")?,
    )?;

    let is_monorepo = root.join(".moon/workspace.yml").is_file();
    let app_root = if root.join("apps/web/package.json").is_file() {
        root.join("apps/web")
    } else {
        root.clone()
    };
    let rust_root = if let Some(explicit) = args.api_path.as_deref() {
        if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            root.join(explicit)
        }
    } else if root.join("services/api/Cargo.toml").is_file() {
        root.join("services/api")
    } else if is_monorepo && let Ok(target) = resolve_rust_api_target(&root, None) {
        target.dir
    } else {
        root.clone()
    };

    let project_name = fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| resolve_project_name(&root, None));
    let mut writer = TemplateWriter::new(WriteMode::from_force(args.force));
    let mut skill_cmds = Vec::new();
    let mut needs_pnpm_install = false;

    let skills_report = scan_skills(None, false);
    let global_skills: BTreeSet<String> = skills_report
        .global_skills
        .into_iter()
        .map(|s| s.name)
        .collect();

    // Track Rust capability toggles together if both rust-db and rust-cache are requested
    let mut touch_rust = false;
    let mut want_rust_db = false;
    let mut want_rust_cache = false;

    for cap in &args.capabilities {
        match cap {
            Capability::Nuqs => {
                ensure_js_project(&app_root)?;
                add_catalog_and_dep(
                    &root,
                    &app_root,
                    "nuqs",
                    &pkg_version_spec(&baseline, "nuqs", "2.10.3", "latest"),
                    false,
                )?;
                let layout = app_root.join("src/app/layout.tsx");
                if layout.is_file() {
                    let current = fs::read_to_string(&layout)?;
                    if !current.contains("NuqsAdapter") {
                        writer.write_rendered_force(
                            &layout,
                            &build_app_layout_tsx(&project_name, true),
                            FileMode::Regular,
                        )?;
                    }
                }
                needs_pnpm_install = true;
            }
            Capability::Query => {
                ensure_js_project(&app_root)?;
                add_catalog_and_dep(
                    &root,
                    &app_root,
                    "@tanstack/react-query",
                    &pkg_version_spec(&baseline, "@tanstack/react-query", "5.109.0", "latest"),
                    false,
                )?;
                needs_pnpm_install = true;
            }
            Capability::Drizzle => {
                ensure_js_project(&app_root)?;
                add_catalog_and_dep(
                    &root,
                    &app_root,
                    "drizzle-orm",
                    &pkg_version_spec(&baseline, "drizzle-orm", "1.0.0-rc.6", "rc"),
                    false,
                )?;
                add_catalog_and_dep(
                    &root,
                    &app_root,
                    "drizzle-kit",
                    &pkg_version_spec(&baseline, "drizzle-kit", "1.0.0-rc.6", "rc"),
                    true,
                )?;
                add_package_scripts(
                    &app_root,
                    &[
                        ("db:generate", "drizzle-kit generate"),
                        ("db:migrate", "drizzle-kit migrate"),
                    ],
                )?;
                skill_cmds.push("pnpm approve drizzle-kit".to_owned());
                needs_pnpm_install = true;
            }
            Capability::Auth => {
                ensure_js_project(&app_root)?;
                add_catalog_and_dep(
                    &root,
                    &app_root,
                    "better-auth",
                    &pkg_version_spec(&baseline, "better-auth", "1.7.32", "latest"),
                    false,
                )?;
                let auth_templates = mold_root.join("skills/mold-add-auth/resources");
                let replacements = BTreeMap::new();
                writer.copy_template(
                    &auth_templates.join("auth.ts.tmpl"),
                    &app_root.join("src/server/auth.ts"),
                    &replacements,
                    FileMode::Regular,
                )?;
                writer.copy_template(
                    &auth_templates.join("safe-action-authed.ts.tmpl"),
                    &app_root.join("src/lib/safe-action.ts"),
                    &replacements,
                    FileMode::Regular,
                )?;
                if !global_skills.contains("better-auth") {
                    skill_cmds.push(
                        "pnpm dlx skills add better-auth/skills -a antigravity -p -y".to_owned(),
                    );
                }
                needs_pnpm_install = true;
            }
            Capability::RustDb => {
                touch_rust = true;
                want_rust_db = true;
            }
            Capability::RustCache => {
                touch_rust = true;
                want_rust_cache = true;
            }
            Capability::Terraform => {
                let tf_templates = mold_root.join("skills/mold-add-terraform/resources/templates");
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

                let has_db = detect_existing_db(&app_root, &rust_root) || want_rust_db;
                let mut replacements = BTreeMap::new();
                replacements.insert("__PROJECT_NAME__", project_name.clone());
                replacements.insert("__TF_MINOR__", tf_minor);
                replacements.insert("__GOOGLE_MAJOR__", google_major.to_owned());
                replacements.insert(
                    "__ENABLE_DATABASE_SECRET__",
                    if has_db { "true" } else { "false" }.to_owned(),
                );

                scaffold_terraform(
                    &tf_templates,
                    &root,
                    is_monorepo,
                    &replacements,
                    &mut writer,
                )?;
                if is_monorepo {
                    let init_templates = mold_root.join("skills/mold-init/resources/templates");
                    writer.copy_template(
                        &init_templates.join("moon/tasks-terraform.yml.tmpl"),
                        &root.join(".moon/tasks/tag-terraform.yml"),
                        &replacements,
                        FileMode::Regular,
                    )?;
                    ensure_knip_root_ignore_binary(&root, "terraform")?;
                }
            }
            Capability::Contracts => {
                if !is_monorepo || !root.join("apps/web/package.json").is_file() {
                    bail!(
                        "contracts requires a Moon monorepo with apps/web and a Rust API crate (pass --api-path if not at services/api)"
                    );
                }
                let api_target = resolve_rust_api_target(&root, args.api_path.as_deref())?;
                scaffold_contracts(&root, &project_name, &api_target, &baseline, &mut writer)?;
                needs_pnpm_install = true;
            }
            Capability::Compose => {
                scaffold_compose(&root, &project_name, args.redis, &mut writer)?;
            }
            Capability::SafetyHooks => {
                let init_templates = mold_root.join("skills/mold-init/resources/templates");
                let hooks_path = root.join(".agents/hooks.json");
                let template_enabled = set_safety_guard_enabled(
                    &fs::read_to_string(init_templates.join("hooks.json.tmpl"))?,
                    true,
                );
                let updated = if hooks_path.is_file() {
                    let existing = fs::read_to_string(&hooks_path)?;
                    let parsed: Value = serde_json::from_str(&existing).with_context(|| {
                        format!(
                            "malformed {} (refusing to overwrite custom hooks)",
                            hooks_path.display()
                        )
                    })?;
                    let has_guard_key = parsed
                        .get("pre-tool-safety-guard")
                        .and_then(Value::as_object)
                        .is_some();
                    if has_guard_key {
                        set_safety_guard_enabled(&existing, true)
                    } else {
                        merge_managed_hooks(Some(&existing), &template_enabled, false)
                    }
                } else {
                    template_enabled
                };
                writer.write_rendered_force(&hooks_path, &updated, FileMode::Regular)?;
            }
        }
    }

    if touch_rust {
        let cargo_path = rust_root.join("Cargo.toml");
        if !cargo_path.is_file() {
            bail!("no Rust Cargo.toml found at {}", cargo_path.display());
        }
        let existing_cargo = fs::read_to_string(&cargo_path)?;
        let has_db = want_rust_db || existing_cargo.contains("sqlx =");
        let has_cache = want_rust_cache || existing_cargo.contains("moka =");
        let crate_name = extract_crate_name(&existing_cargo).unwrap_or_else(|| {
            if is_monorepo {
                format!("{project_name}-api")
            } else {
                project_name.clone()
            }
        });
        let crate_ident = crate_name.replace('-', "_");
        let rust_version = baseline
            .rust_stable
            .as_ref()
            .and_then(|r| r.version.as_deref())
            .unwrap_or("1.101.0");
        let rust_edition = baseline
            .rust_stable
            .as_ref()
            .and_then(|r| r.edition.as_deref())
            .unwrap_or("2024");

        let mut replacements = BTreeMap::new();
        replacements.insert("__CRATE_NAME__", crate_name.clone());
        replacements.insert("__CRATE_IDENT__", crate_ident.clone());
        replacements.insert("__RUST_VERSION__", rust_version.to_owned());

        let rust_templates = mold_root.join("skills/mold-add-rust/resources/templates");
        let rust_spec = RustScaffoldSpec {
            rust_templates: &rust_templates,
            root: &root,
            rust_root: &rust_root,
            crate_name: &crate_name,
            crate_ident: &crate_ident,
            rust_version,
            rust_edition,
            baseline: &baseline,
            is_monorepo,
            with_db: has_db,
            with_cache: has_cache,
            with_contracts: root.join("packages/contracts/package.json").is_file(),
            replacements: &replacements,
        };
        let next_cargo = build_rust_crate_cargo_toml(&rust_spec);
        writer.write_rendered_force(&cargo_path, &next_cargo, FileMode::Regular)?;

        let mut rust_writer = TemplateWriter::new(WriteMode::Overwrite);
        write_rust_sources(&rust_spec, &mut rust_writer)?;
        let (rust_written, rust_skipped) = rust_writer.into_parts();
        let (mut written, mut skipped) = writer.into_parts();
        written.extend(rust_written);
        skipped.extend(rust_skipped);
        finish_add_output(
            &root,
            &written,
            &skipped,
            &skill_cmds,
            args.install,
            needs_pnpm_install,
        )?;
        return Ok(());
    }

    let (written, skipped) = writer.into_parts();
    finish_add_output(
        &root,
        &written,
        &skipped,
        &skill_cmds,
        args.install,
        needs_pnpm_install,
    )?;
    Ok(())
}

fn finish_add_output(
    root: &Path,
    written: &[std::path::PathBuf],
    skipped: &[std::path::PathBuf],
    skill_cmds: &[String],
    install: bool,
    needs_pnpm_install: bool,
) -> Result<()> {
    if install && needs_pnpm_install {
        let status = Command::new("pnpm")
            .arg("install")
            .current_dir(root)
            .status()
            .context("running pnpm install")?;
        if !status.success() {
            bail!("pnpm install failed");
        }
    }
    if install {
        for cmd in skill_cmds {
            let parts: Vec<&str> = cmd.split_whitespace().collect();
            if let Some((bin, rest)) = parts.split_first() {
                let status = Command::new(bin)
                    .args(rest)
                    .current_dir(root)
                    .status()
                    .with_context(|| format!("running {cmd}"))?;
                if !status.success() {
                    bail!("command failed: {cmd}");
                }
            }
        }
    }

    println!("Added capabilities to {}:", root.display());
    println!("- Files updated/written: {}", written.len());
    if !skipped.is_empty() {
        println!("- Files skipped: {}", skipped.len());
    }
    if !install && !skill_cmds.is_empty() {
        println!("- Follow-up skill commands:");
        for cmd in skill_cmds {
            println!("    {cmd}");
        }
    }
    Ok(())
}

fn ensure_js_project(app_root: &Path) -> Result<()> {
    if !app_root.join("package.json").is_file() {
        bail!("no package.json found at {}", app_root.display());
    }
    Ok(())
}

fn detect_existing_db(app_root: &Path, rust_root: &Path) -> bool {
    let has_drizzle = fs::read_to_string(app_root.join("package.json"))
        .is_ok_and(|s| s.contains("\"drizzle-orm\""));
    let has_sqlx =
        fs::read_to_string(rust_root.join("Cargo.toml")).is_ok_and(|s| s.contains("sqlx ="));
    has_drizzle || has_sqlx
}

fn extract_crate_name(cargo_toml: &str) -> Option<String> {
    let parsed: toml::Table = toml::from_str(cargo_toml).ok()?;
    parsed
        .get("package")?
        .get("name")?
        .as_str()
        .map(str::to_owned)
}

fn add_catalog_and_dep(
    root: &Path,
    app_root: &Path,
    pkg_name: &str,
    version_spec: &str,
    is_dev: bool,
) -> Result<()> {
    let ws_path = root.join("pnpm-workspace.yaml");
    if ws_path.is_file() {
        let mut yaml = fs::read_to_string(&ws_path)?;
        let formatted_key = if pkg_name.contains('@') || pkg_name.contains('/') {
            format!("\"{pkg_name}\"")
        } else {
            pkg_name.to_owned()
        };
        let key_prefix = format!("  {formatted_key}:");
        if !yaml.lines().any(|l| l.starts_with(&key_prefix)) {
            if !yaml.ends_with('\n') {
                yaml.push('\n');
            }
            yaml.push_str(&format!("  {formatted_key}: \"{version_spec}\"\n"));
            fs::write(&ws_path, yaml)?;
        }
    }

    let pkg_path = app_root.join("package.json");
    let mut pkg: Value = serde_json::from_str(&fs::read_to_string(&pkg_path)?)?;
    let section = if is_dev {
        "devDependencies"
    } else {
        "dependencies"
    };
    if let Some(obj) = pkg.get_mut(section).and_then(Value::as_object_mut) {
        obj.insert(pkg_name.to_owned(), json!("catalog:"));
    }
    fs::write(
        &pkg_path,
        format!("{}\n", serde_json::to_string_pretty(&pkg)?),
    )?;
    Ok(())
}

fn add_package_scripts(app_root: &Path, entries: &[(&str, &str)]) -> Result<()> {
    let pkg_path = app_root.join("package.json");
    let mut pkg: Value = serde_json::from_str(&fs::read_to_string(&pkg_path)?)?;
    if let Some(scripts) = pkg.get_mut("scripts").and_then(Value::as_object_mut) {
        for (k, v) in entries {
            scripts.insert((*k).to_owned(), json!(v));
        }
    }
    fs::write(
        &pkg_path,
        format!("{}\n", serde_json::to_string_pretty(&pkg)?),
    )?;
    Ok(())
}

fn ensure_knip_root_ignore_binary(root: &Path, binary: &str) -> Result<()> {
    let knip_path = root.join("knip.json");
    if !knip_path.is_file() {
        return Ok(());
    }
    let Ok(mut knip) = serde_json::from_str::<Value>(&fs::read_to_string(&knip_path)?) else {
        return Ok(());
    };
    let Some(root_ws) = knip
        .get_mut("workspaces")
        .and_then(|w| w.get_mut("."))
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    let bins = root_ws.entry("ignoreBinaries").or_insert_with(|| json!([]));
    if let Some(arr) = bins.as_array_mut()
        && !arr.iter().any(|v| v.as_str() == Some(binary))
    {
        arr.push(json!(binary));
        fs::write(
            &knip_path,
            format!("{}\n", serde_json::to_string_pretty(&knip)?),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{ScaffoldArgs, Stack, Topology};
    use crate::commands::scaffold::scaffold_project;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn mold_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn promotes_nextjs_capabilities_idempotently() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        scaffold_project(
            &mold_root(),
            &ScaffoldArgs {
                target: root.to_path_buf(),
                name: Some("demo-web".to_owned()),
                topology: Topology::Single,
                stacks: vec![Stack::Nextjs],
                nuqs: false,
                drizzle: false,
                auth: false,
                query: false,
                rust_db: false,
                rust_cache: false,
                terraform: false,
                contracts: false,
                compose: false,
                redis: false,
                safety_hooks: false,
                no_ui_starters: false,
                force: true,
                install: false,
                skills: false,
            },
        )
        .expect("scaffold nextjs");

        let add_args = AddArgs {
            target: root.to_path_buf(),
            capabilities: vec![
                Capability::Nuqs,
                Capability::Query,
                Capability::Drizzle,
                Capability::Auth,
            ],
            redis: false,
            api_path: None,
            force: false,
            install: false,
        };
        run(&mold_root(), &add_args).expect("first add");

        let layout = fs::read_to_string(root.join("src/app/layout.tsx")).expect("layout");
        assert!(layout.contains("NuqsAdapter"));
        let pkg = fs::read_to_string(root.join("package.json")).expect("pkg");
        assert!(pkg.contains("\"nuqs\": \"catalog:\""));
        assert!(pkg.contains("\"@tanstack/react-query\": \"catalog:\""));
        assert!(pkg.contains("\"drizzle-orm\": \"catalog:\""));
        assert!(pkg.contains("\"drizzle-kit\": \"catalog:\""));
        assert!(pkg.contains("\"better-auth\": \"catalog:\""));
        assert!(pkg.contains("\"db:migrate\""));
        assert!(root.join("src/server/auth.ts").is_file());

        // Second run is idempotent (catalog entries not duplicated)
        let ws_before = fs::read_to_string(root.join("pnpm-workspace.yaml")).expect("ws before");
        run(&mold_root(), &add_args).expect("second add");
        let ws_after = fs::read_to_string(root.join("pnpm-workspace.yaml")).expect("ws after");
        assert_eq!(ws_before, ws_after);
    }

    #[test]
    fn promotes_stateless_rust_and_rejects_mismatched_stack() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        scaffold_project(
            &mold_root(),
            &ScaffoldArgs {
                target: root.to_path_buf(),
                name: Some("demo-api".to_owned()),
                topology: Topology::Single,
                stacks: vec![Stack::Rust],
                nuqs: false,
                drizzle: false,
                auth: false,
                query: false,
                rust_db: false,
                rust_cache: false,
                terraform: false,
                contracts: false,
                compose: false,
                redis: false,
                safety_hooks: false,
                no_ui_starters: false,
                force: true,
                install: false,
                skills: false,
            },
        )
        .expect("scaffold rust");

        // Adding Next.js capability to a Rust-only project must fail clearly
        let mismatch = run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Nuqs],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        );
        assert!(mismatch.is_err());

        // Promoting rust-db + rust-cache + terraform wires sqlx, moka, and enables DB secret
        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![
                    Capability::RustDb,
                    Capability::RustCache,
                    Capability::Terraform,
                ],
                redis: false,
                api_path: None,
                force: true,
                install: false,
            },
        )
        .expect("promote rust");

        let cargo = fs::read_to_string(root.join("Cargo.toml")).expect("cargo");
        assert!(cargo.contains("sqlx ="));
        assert!(cargo.contains("moka ="));
        assert!(root.join("migrations/0001_init.sql").is_file());
        let tf_vars =
            fs::read_to_string(root.join("infra/gcp/variables.tf")).expect("tf variables");
        assert!(tf_vars.contains("default     = true"));
    }

    #[test]
    fn promotes_contracts_compose_and_safety_hooks_in_monorepo() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        scaffold_project(
            &mold_root(),
            &ScaffoldArgs {
                target: root.to_path_buf(),
                name: Some("mono-app".to_owned()),
                topology: Topology::Monorepo,
                stacks: vec![Stack::Nextjs, Stack::Rust],
                nuqs: true,
                drizzle: false,
                auth: false,
                query: false,
                rust_db: false,
                rust_cache: false,
                terraform: false,
                contracts: false,
                compose: false,
                redis: false,
                safety_hooks: false,
                no_ui_starters: false,
                force: true,
                install: false,
                skills: false,
            },
        )
        .expect("scaffold monorepo");

        // Disabled by default
        let hooks_before = fs::read_to_string(root.join(".agents/hooks.json")).expect("hooks");
        assert!(hooks_before.contains("\"enabled\": false"));

        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![
                    Capability::Contracts,
                    Capability::Compose,
                    Capability::SafetyHooks,
                ],
                redis: true,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add contracts/compose/safety-hooks");

        assert!(root.join("packages/contracts/orval.config.ts").is_file());
        assert!(root.join("packages/contracts/src/fetcher.ts").is_file());
        assert!(root.join("packages/contracts/src/generated.ts").is_file());
        let contracts_moon =
            fs::read_to_string(root.join("packages/contracts/moon.yml")).expect("contracts moon");
        assert!(contracts_moon.contains("inheritedTasks:"));
        assert!(contracts_moon.contains("- \"test-changed\""));
        assert!(contracts_moon.contains("mergeDeps: \"replace\""));
        assert!(
            fs::read_to_string(root.join("packages/contracts/package.json"))
                .expect("contracts pkg")
                .contains("\"typescript\": \"catalog:\"")
        );
        assert!(
            fs::read_to_string(root.join("pnpm-workspace.yaml"))
                .expect("ws")
                .contains("esbuild: true")
        );
        assert!(
            fs::read_to_string(root.join("services/api/moon.yml"))
                .expect("api moon")
                .contains("export-openapi:")
        );
        assert!(
            fs::read_to_string(root.join("apps/web/package.json"))
                .expect("web pkg")
                .contains("\"@mono-app/contracts\": \"workspace:*\"")
        );
        let compose = fs::read_to_string(root.join("compose.yaml")).expect("compose");
        assert!(compose.contains("postgres:17-alpine"));
        assert!(compose.contains("valkey/valkey:8-alpine"));
        let hooks_after = fs::read_to_string(root.join(".agents/hooks.json")).expect("hooks after");
        assert!(hooks_after.contains("\"enabled\": true"));
    }

    #[test]
    fn add_compose_redis_upgrades_existing_postgres_compose_non_destructively() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        scaffold_project(
            &mold_root(),
            &ScaffoldArgs {
                target: root.to_path_buf(),
                name: Some("db-app".to_owned()),
                topology: Topology::Single,
                stacks: vec![Stack::Rust],
                nuqs: false,
                drizzle: false,
                auth: false,
                query: false,
                rust_db: true,
                rust_cache: false,
                terraform: false,
                contracts: false,
                compose: true,
                redis: false,
                safety_hooks: false,
                no_ui_starters: false,
                force: true,
                install: false,
                skills: false,
            },
        )
        .expect("scaffold compose postgres");

        // User adds custom var to .env.example
        let mut env_raw = fs::read_to_string(root.join(".env.example")).expect("env");
        env_raw.push_str("CUSTOM_API_KEY=demo\n");
        fs::write(root.join(".env.example"), env_raw).expect("write env");

        // Running `mold add compose --redis` WITHOUT --force must splice Valkey & preserve custom env
        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Compose],
                redis: true,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add compose --redis");

        let compose = fs::read_to_string(root.join("compose.yaml")).expect("compose");
        assert!(compose.contains("postgres:17-alpine"));
        assert!(compose.contains("valkey/valkey:8-alpine"));
        assert!(compose.contains("valkeydata:"));
        let env_after = fs::read_to_string(root.join(".env.example")).expect("env after");
        assert!(env_after.contains("CUSTOM_API_KEY=demo"));
        assert!(env_after.contains("REDIS_URL=redis://127.0.0.1:6379"));
    }

    #[test]
    fn add_contracts_backfills_pre_v23_api_export_and_openapi_spec() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        scaffold_project(
            &mold_root(),
            &ScaffoldArgs {
                target: root.to_path_buf(),
                name: Some("legacy-mono".to_owned()),
                topology: Topology::Monorepo,
                stacks: vec![Stack::Nextjs, Stack::Rust],
                nuqs: false,
                drizzle: false,
                auth: false,
                query: false,
                rust_db: false,
                rust_cache: false,
                terraform: false,
                contracts: false,
                compose: false,
                redis: false,
                safety_hooks: false,
                no_ui_starters: false,
                force: true,
                install: false,
                skills: false,
            },
        )
        .expect("scaffold");

        // Simulate a Mold v2.2 repo without export_openapi.rs or openapi_spec()
        let _ = fs::remove_file(root.join("services/api/src/bin/export_openapi.rs"));
        fs::write(
            root.join("services/api/src/openapi.rs"),
            r#"pub fn router(state: AppState) -> Router {
    let (router, api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::liveness))
        .with_state(state)
        .split_for_parts();
    router
}
"#,
        )
        .expect("legacy openapi.rs");

        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Contracts],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add contracts backfill");

        assert!(
            root.join("services/api/src/bin/export_openapi.rs")
                .is_file()
        );
        let openapi =
            fs::read_to_string(root.join("services/api/src/openapi.rs")).expect("openapi.rs");
        assert!(openapi.contains("pub fn openapi_spec()"));
    }

    #[test]
    fn add_contracts_auto_detects_backend_crate_and_patches_dockerfile_web() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".moon")).expect("moon");
        fs::write(
            root.join(".moon/workspace.yml"),
            "projects:\n  globs:\n    - \"apps/*\"\n    - \"crates/*\"\n    - \"packages/*\"\n",
        )
        .expect("ws");
        fs::write(
            root.join("package.json"),
            r#"{"name":"tracker","private":true,"type":"module"}"#,
        )
        .expect("root pkg");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "packages:\n  - \"apps/*\"\n\nallowBuilds:\n  lefthook: true\n\ncatalog:\n  typescript: \"^7.1.2\"\n",
        )
        .expect("pnpm ws");
        fs::create_dir_all(root.join("apps/web")).expect("web");
        fs::write(
            root.join("apps/web/package.json"),
            r#"{"name":"@tracker/web","dependencies":{"next":"catalog:"}}"#,
        )
        .expect("web pkg");

        // Multi-crate Rust workspace under crates/* (no services/api)
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n",
        )
        .expect("root cargo");
        fs::create_dir_all(root.join("crates/tracker-core/src")).expect("core");
        fs::write(
            root.join("crates/tracker-core/Cargo.toml"),
            "[package]\nname = \"tracker-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .expect("core cargo");
        fs::write(
            root.join("crates/tracker-core/moon.yml"),
            "language: \"rust\"\ntags:\n  - \"shared-rust\"\n",
        )
        .expect("core moon");

        fs::create_dir_all(root.join("crates/tracker-api/src")).expect("api");
        fs::write(
            root.join("crates/tracker-api/Cargo.toml"),
            "[package]\nname = \"tracker-api\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nutoipa = \"6\"\n",
        )
        .expect("api cargo");
        fs::write(
            root.join("crates/tracker-api/moon.yml"),
            "language: \"rust\"\nlayer: \"application\"\nstack: \"backend\"\ntags:\n  - \"backend\"\n  - \"rust\"\n",
        )
        .expect("api moon");
        fs::write(
            root.join("crates/tracker-api/src/openapi.rs"),
            "pub fn openapi_spec() -> utoipa::openapi::OpenApi { todo!() }\n",
        )
        .expect("openapi.rs");

        // Existing Dockerfile.web copying apps/web/package.json and apps/web
        fs::write(
            root.join("Dockerfile.web"),
            concat!(
                "FROM node:26-alpine AS deps\n",
                "WORKDIR /app\n",
                "COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./\n",
                "COPY apps/web/package.json ./apps/web/package.json\n",
                "RUN pnpm install --frozen-lockfile\n",
                "COPY apps/web ./apps/web\n",
                "RUN pnpm --filter @tracker/web build\n",
            ),
        )
        .expect("Dockerfile.web");

        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Contracts],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add contracts auto-detect");

        let orval = fs::read_to_string(root.join("packages/contracts/orval.config.ts"))
            .expect("orval.config.ts");
        assert!(orval.contains("\"../../crates/tracker-api/openapi.json\""));

        let contracts_moon =
            fs::read_to_string(root.join("packages/contracts/moon.yml")).expect("contracts moon");
        assert!(contracts_moon.contains("- \"tracker-api:export-openapi\""));
        assert!(contracts_moon.contains("- \"/crates/tracker-api/openapi.json\""));

        let api_moon =
            fs::read_to_string(root.join("crates/tracker-api/moon.yml")).expect("api moon");
        assert!(api_moon.contains("tasks:\n  export-openapi:"));

        let export_bin =
            fs::read_to_string(root.join("crates/tracker-api/src/bin/export_openapi.rs"))
                .expect("export_openapi.rs");
        assert!(export_bin.contains("tracker_api::openapi::openapi_spec()"));

        let dockerfile = fs::read_to_string(root.join("Dockerfile.web")).expect("Dockerfile.web");
        assert!(
            dockerfile
                .contains("COPY packages/contracts/package.json ./packages/contracts/package.json")
        );
        assert!(dockerfile.contains("COPY packages/contracts ./packages/contracts"));

        // Re-running must be idempotent on Dockerfile.web
        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Contracts],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add contracts second run");
        let dockerfile_after =
            fs::read_to_string(root.join("Dockerfile.web")).expect("Dockerfile.web after");
        assert_eq!(dockerfile, dockerfile_after);
    }

    #[test]
    fn add_contracts_requires_or_honors_explicit_api_path_when_ambiguous() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".moon")).expect("moon");
        fs::write(root.join(".moon/workspace.yml"), "projects:\n  globs: []\n").expect("ws");
        fs::write(
            root.join("package.json"),
            r#"{"name":"multi","private":true,"type":"module"}"#,
        )
        .expect("root pkg");
        fs::write(root.join("pnpm-workspace.yaml"), "catalog:\n").expect("pnpm ws");
        fs::create_dir_all(root.join("apps/web")).expect("web");
        fs::write(
            root.join("apps/web/package.json"),
            r#"{"name":"@multi/web","dependencies":{}}"#,
        )
        .expect("web pkg");
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .expect("root cargo");

        for (dir, id) in [
            ("crates/admin-api", "admin-api"),
            ("crates/public-api", "pub-api"),
        ] {
            fs::create_dir_all(root.join(dir).join("src")).expect("crate dir");
            fs::write(
                root.join(dir).join("Cargo.toml"),
                format!("[package]\nname = \"{id}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
            )
            .expect("cargo");
            fs::write(
                root.join(dir).join("moon.yml"),
                format!("id: \"{id}\"\nlanguage: \"rust\"\ntags:\n  - \"backend\"\n"),
            )
            .expect("moon");
        }

        // Ambiguous without --api-path
        let ambiguous = run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Contracts],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        );
        assert!(ambiguous.is_err());

        // Explicit --api-path resolves cleanly and respects custom moon.yml `id:`
        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::Contracts],
                redis: false,
                api_path: Some(PathBuf::from("crates/public-api")),
                force: false,
                install: false,
            },
        )
        .expect("add contracts with --api-path");

        let contracts_moon =
            fs::read_to_string(root.join("packages/contracts/moon.yml")).expect("contracts moon");
        assert!(contracts_moon.contains("- \"pub-api:export-openapi\""));
        assert!(contracts_moon.contains("- \"/crates/public-api/openapi.json\""));
    }

    #[test]
    fn add_safety_hooks_preserves_loom_git_guard_and_custom_hooks() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::create_dir_all(root.join(".agents")).expect(".agents dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{
  "loom-git-guard": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [{ "type": "command", "command": "python3 loom", "timeout": 5 }]
      }
    ]
  }
}
"#,
        )
        .expect("write hooks.json");

        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::SafetyHooks],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("add safety-hooks");

        let merged: Value = serde_json::from_str(
            &fs::read_to_string(root.join(".agents/hooks.json")).expect("read merged hooks.json"),
        )
        .expect("parse merged hooks.json");
        assert!(
            merged.get("loom-git-guard").is_some(),
            "loom-git-guard must be preserved when adding safety-hooks"
        );
        assert_eq!(
            merged
                .get("pre-tool-safety-guard")
                .and_then(|v| v.get("enabled"))
                .and_then(Value::as_bool),
            Some(true),
            "pre-tool-safety-guard must be enabled"
        );

        // Also test when pre-tool-safety-guard already exists disabled alongside loom-git-guard
        let disabled = set_safety_guard_enabled(
            &fs::read_to_string(root.join(".agents/hooks.json")).expect("read hooks"),
            false,
        );
        fs::write(root.join(".agents/hooks.json"), disabled).expect("write disabled hooks");
        run(
            &mold_root(),
            &AddArgs {
                target: root.to_path_buf(),
                capabilities: vec![Capability::SafetyHooks],
                redis: false,
                api_path: None,
                force: false,
                install: false,
            },
        )
        .expect("re-enable safety-hooks");
        let re_enabled: Value = serde_json::from_str(
            &fs::read_to_string(root.join(".agents/hooks.json")).expect("read re-enabled"),
        )
        .expect("parse re-enabled");
        assert!(re_enabled.get("loom-git-guard").is_some());
        assert_eq!(
            re_enabled
                .get("pre-tool-safety-guard")
                .and_then(|v| v.get("enabled"))
                .and_then(Value::as_bool),
            Some(true),
        );
    }
}
