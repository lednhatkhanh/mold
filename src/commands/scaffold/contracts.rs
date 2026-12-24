//! Build-time OpenAPI -> TypeScript contracts scaffolding (`packages/contracts/` via Orval).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::commands::check_upstream::PortableBaseline;

use super::rust::build_export_openapi_bin;
use super::templates::{FileMode, TemplateWriter, pkg_version_spec};

const GENERATED_IGNORE_PATTERN: &str = "**/packages/contracts/src/generated.ts";
const LEGACY_SCHEMA_IGNORE_PATTERN: &str = "**/packages/contracts/src/schema.d.ts";

/// Scaffolds `packages/contracts/` (Orval native Fetch client, 100% TypeScript 7 Go native)
/// and wires it to `services/api` and `apps/web`.
///
/// # Errors
///
/// Returns an error if writing template files, backfilling `export_openapi`, or updating
/// workspace manifests fails.
pub fn scaffold_contracts(
    root: &Path,
    project_name: &str,
    baseline: &PortableBaseline,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let pkg_dir = root.join("packages/contracts");
    let orval_ver = pkg_version_spec(baseline, "orval", "8.55.0", "latest");

    let ws_path = root.join("pnpm-workspace.yaml");
    ensure_workspace_packages_glob(&ws_path, "packages/*")?;
    ensure_allow_build(&ws_path, "esbuild")?;
    ensure_catalog_entries(&ws_path, &[("orval", &orval_ver)])?;

    let pkg_json = json!({
        "name": format!("@{project_name}/contracts"),
        "private": true,
        "type": "module",
        "exports": {
            ".": "./src/generated.ts",
            "./fetcher": "./src/fetcher.ts"
        },
        "scripts": {
            "generate": "orval --config ./orval.config.ts",
            "typecheck": "tsc --noEmit"
        },
        "devDependencies": {
            "orval": "catalog:",
            "typescript": "catalog:"
        }
    });
    writer.write_rendered(
        &pkg_dir.join("package.json"),
        &format!("{}\n", serde_json::to_string_pretty(&pkg_json)?),
        FileMode::Regular,
    )?;

    let tsconfig = json!({
        "extends": "../../tsconfig.base.json",
        "compilerOptions": {
            "lib": ["dom", "esnext"],
            "noEmit": true,
            "allowImportingTsExtensions": true,
            "rewriteRelativeImportExtensions": false
        },
        "include": ["src/**/*.ts", "orval.config.ts"]
    });
    writer.write_rendered(
        &pkg_dir.join("tsconfig.json"),
        &format!("{}\n", serde_json::to_string_pretty(&tsconfig)?),
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("orval.config.ts"),
        "import { defineConfig } from \"orval\";\n\nexport default defineConfig({\n  api: {\n    input: \"../../services/api/openapi.json\",\n    output: {\n      target: \"./src/generated.ts\",\n      client: \"fetch\",\n      override: {\n        mutator: {\n          path: \"./src/fetcher.ts\",\n          name: \"apiFetch\",\n        },\n      },\n    },\n  },\n});\n",
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("src/fetcher.ts"),
        "export type ApiFetchOptions = RequestInit & {\n  readonly baseUrl?: string;\n};\n\nexport async function apiFetch<T>(url: string, options?: ApiFetchOptions): Promise<T> {\n  const { baseUrl = \"\", ...init } = options ?? {};\n  const response = await fetch(`${baseUrl}${url}`, init);\n  const text = [204, 205, 304].includes(response.status) ? \"\" : await response.text();\n  const data: unknown = text ? JSON.parse(text) : {};\n  return {\n    data,\n    status: response.status,\n    headers: response.headers,\n  } as T;\n}\n",
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("src/generated.ts"),
        "export {};\n",
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("moon.yml"),
        "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"typescript\"\nlayer: \"library\"\nstack: \"backend\"\ntags:\n  - \"contracts\"\n  - \"shared-ts\"\n\ntasks:\n  generate:\n    command: \"orval --config ./orval.config.ts\"\n    deps:\n      - \"api:export-openapi\"\n    inputs:\n      - \"orval.config.ts\"\n      - \"src/fetcher.ts\"\n      - \"/services/api/openapi.json\"\n    outputs:\n      - \"src/generated.ts\"\n\n  typecheck:\n    command: \"tsc --noEmit\"\n    deps:\n      - \"~:generate\"\n\n  build:\n    command: \"noop\"\n    deps:\n      - \"~:generate\"\n",
        FileMode::Regular,
    )?;

    // Ensure apps/web depends on @<project_name>/contracts
    let web_pkg_path = root.join("apps/web/package.json");
    if web_pkg_path.is_file() {
        let mut web_pkg: Value = serde_json::from_str(&fs::read_to_string(&web_pkg_path)?)?;
        let dep_name = format!("@{project_name}/contracts");
        if let Some(deps) = web_pkg
            .get_mut("dependencies")
            .and_then(Value::as_object_mut)
            && !deps.contains_key(&dep_name)
        {
            deps.insert(dep_name, json!("workspace:*"));
            fs::write(
                &web_pkg_path,
                format!("{}\n", serde_json::to_string_pretty(&web_pkg)?),
            )?;
        }
    }

    // Ensure knip.json tracks packages/contracts
    let knip_path = root.join("knip.json");
    if knip_path.is_file()
        && let Ok(mut knip) = serde_json::from_str::<Value>(&fs::read_to_string(&knip_path)?)
        && let Some(workspaces) = knip.get_mut("workspaces").and_then(Value::as_object_mut)
    {
        let mut changed = false;
        if !workspaces.contains_key("packages/contracts") {
            workspaces.insert(
                "packages/contracts".to_owned(),
                json!({
                    "project": ["src/**/*.ts"]
                }),
            );
            changed = true;
        }
        let dep_name = format!("@{project_name}/contracts");
        if let Some(web_ws) = workspaces
            .get_mut("apps/web")
            .and_then(Value::as_object_mut)
        {
            let ignore_deps = web_ws
                .entry("ignoreDependencies")
                .or_insert_with(|| json!([]));
            if let Some(arr) = ignore_deps.as_array_mut()
                && !arr.iter().any(|v| v.as_str() == Some(&dep_name))
            {
                arr.push(json!(dep_name));
                changed = true;
            }
        }
        if changed {
            fs::write(
                &knip_path,
                format!("{}\n", serde_json::to_string_pretty(&knip)?),
            )?;
        }
    }

    // Ensure .oxlintrc.json and oxfmt.config.ts ignore generated contracts output
    ensure_generated_contracts_ignored(root)?;

    // Ensure services/api has export_openapi binary, openapi_spec(), and moon export-openapi task
    ensure_rust_openapi_export(root, writer)?;
    ensure_api_export_openapi_task(&root.join("services/api/moon.yml"))?;

    Ok(())
}

/// Inserts missing `catalog:` entries into `pnpm-workspace.yaml` in place.
///
/// # Errors
///
/// Returns an error if reading or writing `pnpm-workspace.yaml` fails.
pub fn ensure_catalog_entries(ws_path: &Path, entries: &[(&str, &str)]) -> Result<()> {
    if !ws_path.is_file() {
        return Ok(());
    }
    let mut yaml = fs::read_to_string(ws_path)?;
    let mut to_add = BTreeMap::new();
    for &(name, version) in entries {
        let formatted_key = if name.contains('@') || name.contains('/') || name.contains(':') {
            format!("\"{name}\"")
        } else {
            name.to_owned()
        };
        let prefix = format!("  {formatted_key}:");
        if !yaml.lines().any(|l| l.starts_with(&prefix)) {
            to_add.insert(formatted_key, version);
        }
    }
    if to_add.is_empty() {
        return Ok(());
    }
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    for (k, v) in to_add {
        yaml.push_str(&format!("  {k}: \"{v}\"\n"));
    }
    fs::write(ws_path, yaml)?;
    Ok(())
}

/// Ensures `allowBuilds:` in `pnpm-workspace.yaml` includes `pkg: true`.
///
/// # Errors
///
/// Returns an error if reading or writing `pnpm-workspace.yaml` fails.
pub fn ensure_allow_build(ws_path: &Path, pkg: &str) -> Result<()> {
    if !ws_path.is_file() {
        return Ok(());
    }
    let yaml = fs::read_to_string(ws_path)?;
    let entry_prefix = format!("  {pkg}:");
    let quoted_prefix = format!("  \"{pkg}\":");
    if yaml
        .lines()
        .any(|l| l.starts_with(&entry_prefix) || l.starts_with(&quoted_prefix))
    {
        return Ok(());
    }

    let mut out = Vec::new();
    let mut inserted = false;
    for line in yaml.lines() {
        out.push(line.to_owned());
        if !inserted && line.trim() == "allowBuilds:" {
            out.push(format!("  {pkg}: true"));
            inserted = true;
        }
    }
    if !inserted {
        if !out.last().is_some_and(String::is_empty) {
            out.push(String::new());
        }
        out.push("allowBuilds:".to_owned());
        out.push(format!("  {pkg}: true"));
    }
    let mut rendered = out.join("\n");
    rendered.push('\n');
    fs::write(ws_path, rendered)?;
    Ok(())
}

fn ensure_workspace_packages_glob(ws_path: &Path, glob: &str) -> Result<()> {
    if !ws_path.is_file() {
        return Ok(());
    }
    let yaml = fs::read_to_string(ws_path)?;
    let needle_dq = format!("\"{glob}\"");
    let needle_sq = format!("'{glob}'");
    if yaml.contains(&needle_dq) || yaml.contains(&needle_sq) || yaml.contains(&format!("- {glob}"))
    {
        return Ok(());
    }

    let mut out = Vec::new();
    let mut inserted = false;
    for line in yaml.lines() {
        out.push(line.to_owned());
        if !inserted && line.trim() == "packages:" {
            out.push(format!("  - \"{glob}\""));
            inserted = true;
        }
    }
    if !inserted {
        out.insert(0, String::new());
        out.insert(0, format!("  - \"{glob}\""));
        out.insert(0, "packages:".to_owned());
    }
    let mut rendered = out.join("\n");
    rendered.push('\n');
    fs::write(ws_path, rendered)?;
    Ok(())
}

fn ensure_generated_contracts_ignored(root: &Path) -> Result<()> {
    // 1. .oxlintrc.json
    let oxlint_path = root.join(".oxlintrc.json");
    if oxlint_path.is_file()
        && let Ok(mut cfg) = serde_json::from_str::<Value>(&fs::read_to_string(&oxlint_path)?)
        && let Some(patterns) = cfg.get_mut("ignorePatterns").and_then(Value::as_array_mut)
    {
        let mut changed = false;
        for item in patterns.iter_mut() {
            if item.as_str() == Some(LEGACY_SCHEMA_IGNORE_PATTERN) {
                *item = json!(GENERATED_IGNORE_PATTERN);
                changed = true;
            }
        }
        if !patterns
            .iter()
            .any(|v| v.as_str() == Some(GENERATED_IGNORE_PATTERN))
        {
            patterns.push(json!(GENERATED_IGNORE_PATTERN));
            changed = true;
        }
        if changed {
            fs::write(
                &oxlint_path,
                format!("{}\n", serde_json::to_string_pretty(&cfg)?),
            )?;
        }
    }

    // 2. oxfmt.config.ts
    let oxfmt_path = root.join("oxfmt.config.ts");
    if oxfmt_path.is_file() {
        let raw = fs::read_to_string(&oxfmt_path)?;
        if raw.contains(LEGACY_SCHEMA_IGNORE_PATTERN) {
            let replaced = raw.replace(LEGACY_SCHEMA_IGNORE_PATTERN, GENERATED_IGNORE_PATTERN);
            fs::write(&oxfmt_path, replaced)?;
        } else if !raw.contains(GENERATED_IGNORE_PATTERN) && raw.contains("ignorePatterns: [") {
            let updated = raw.replacen(
                "ignorePatterns: [",
                &format!("ignorePatterns: [\n    \"{GENERATED_IGNORE_PATTERN}\","),
                1,
            );
            fs::write(&oxfmt_path, updated)?;
        }
    }
    Ok(())
}

fn ensure_rust_openapi_export(root: &Path, writer: &mut TemplateWriter) -> Result<()> {
    let api_dir = root.join("services/api");
    let cargo_path = api_dir.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Ok(());
    }

    let cargo_raw = fs::read_to_string(&cargo_path)?;
    let crate_name = cargo_raw
        .parse::<toml::Value>()
        .ok()
        .and_then(|v| v.get("package")?.get("name")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "api".to_owned());
    let crate_ident = crate_name.replace('-', "_");

    let export_bin_path = api_dir.join("src/bin/export_openapi.rs");
    if !export_bin_path.is_file() {
        writer.write_rendered(
            &export_bin_path,
            &build_export_openapi_bin(&crate_ident),
            FileMode::Regular,
        )?;
    }

    // Verify services/api/src/openapi.rs exposes `pub fn openapi_spec()` (auto-upgrade unmodified v2.0-v2.2 templates)
    let openapi_rs = api_dir.join("src/openapi.rs");
    if openapi_rs.is_file() {
        let raw = fs::read_to_string(&openapi_rs)?;
        if !raw.contains("fn openapi_spec") {
            if let Some(upgraded) = upgrade_legacy_openapi_rs(&raw) {
                writer.write_rendered_force(&openapi_rs, &upgraded, FileMode::Regular)?;
            } else {
                bail!(
                    "services/api/src/openapi.rs does not define `pub fn openapi_spec() -> utoipa::openapi::OpenApi`. Add `openapi_spec()` (without requiring AppState/PgPool) and re-run `mold add contracts`."
                );
            }
        }
    }
    Ok(())
}

fn upgrade_legacy_openapi_rs(raw: &str) -> Option<String> {
    let start_marker = "pub fn router(state: AppState) -> Router {\n    let (router, api) = ";
    let split_marker = "\n        .with_state(state)\n        .split_for_parts();";
    let start_idx = raw.find(start_marker)?;
    let after_start = start_idx + start_marker.len();
    let split_rel = raw[after_start..].find(split_marker)?;
    let routes_chain = &raw[after_start..after_start + split_rel];
    let tail = &raw[after_start + split_rel + split_marker.len()..];

    let mut out = String::from(&raw[..start_idx]);
    out.push_str(
        "/// Builds the Axum router and OpenAPI spec without requiring runtime state or a database connection.\npub fn openapi_router() -> (Router<AppState>, utoipa::openapi::OpenApi) {\n    ",
    );
    out.push_str(routes_chain);
    out.push_str(
        "\n        .split_for_parts()\n}\n\n/// Returns the assembled OpenAPI specification with zero database or network access.\n#[must_use]\npub fn openapi_spec() -> utoipa::openapi::OpenApi {\n    openapi_router().1\n}\n\n/// Builds the Axum router with automatic OpenAPI registration and Scalar UI at `/docs`.\npub fn router(state: AppState) -> Router {\n    let (router, api) = openapi_router();\n    let router = router.with_state(state);",
    );
    out.push_str(tail);
    Some(out)
}

fn ensure_api_export_openapi_task(api_moon_path: &Path) -> Result<()> {
    if !api_moon_path.is_file() {
        return Ok(());
    }
    let mut yaml = fs::read_to_string(api_moon_path)?;
    if yaml.contains("export-openapi:") {
        return Ok(());
    }
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    yaml.push_str(
        "\n  export-openapi:\n    command: \"cargo run --bin export_openapi -- openapi.json\"\n    inputs:\n      - \"Cargo.toml\"\n      - \"src/**/*\"\n    outputs:\n      - \"openapi.json\"\n    options:\n      mutex: \"cargo-target\"\n",
    );
    fs::write(api_moon_path, yaml)?;
    Ok(())
}

/// Returns the default `services/api/moon.yml` content, optionally including `export-openapi`.
#[must_use]
pub fn build_api_moon_yml(with_contracts: bool) -> String {
    let base = "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"rust\"\nlayer: \"application\"\nstack: \"backend\"\ntags:\n  - \"backend\"\n  - \"rust\"\n\ntasks:\n  dev:\n    command: \"cargo run\"\n    preset: \"server\"\n";
    if with_contracts {
        format!(
            "{base}\n  export-openapi:\n    command: \"cargo run --bin export_openapi -- openapi.json\"\n    inputs:\n      - \"Cargo.toml\"\n      - \"src/**/*\"\n    outputs:\n      - \"openapi.json\"\n    options:\n      mutex: \"cargo-target\"\n"
        )
    } else {
        base.to_owned()
    }
}
