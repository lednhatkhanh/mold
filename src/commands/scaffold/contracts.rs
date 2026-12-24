//! Build-time OpenAPI -> TypeScript contracts scaffolding (`packages/contracts/`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use crate::commands::check_upstream::PortableBaseline;

use super::templates::{FileMode, TemplateWriter, pkg_version_spec};

/// Scaffolds `packages/contracts/` and wires it to `services/api` and `apps/web`.
///
/// # Errors
///
/// Returns an error if writing template files or updating workspace manifests fails.
pub fn scaffold_contracts(
    root: &Path,
    project_name: &str,
    baseline: &PortableBaseline,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let pkg_dir = root.join("packages/contracts");
    let openapi_ts_ver = pkg_version_spec(baseline, "openapi-typescript", "7.13.0", "latest");
    let openapi_fetch_ver = pkg_version_spec(baseline, "openapi-fetch", "0.17.0", "latest");

    ensure_catalog_entries(
        &root.join("pnpm-workspace.yaml"),
        &[
            ("openapi-typescript", &openapi_ts_ver),
            ("openapi-fetch", &openapi_fetch_ver),
        ],
    )?;

    let pkg_json = json!({
        "name": format!("@{project_name}/contracts"),
        "private": true,
        "type": "module",
        "exports": {
            ".": "./src/client.ts",
            "./schema": "./src/schema.d.ts"
        },
        "scripts": {
            "generate": "openapi-typescript ../../services/api/openapi.json -o src/schema.d.ts",
            "typecheck": "tsc --noEmit"
        },
        "dependencies": {
            "openapi-fetch": "catalog:"
        },
        "devDependencies": {
            "openapi-typescript": "catalog:",
            "typescript": "^5.9.3"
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
            "noEmit": true,
            "allowImportingTsExtensions": true,
            "rewriteRelativeImportExtensions": false
        },
        "include": ["src/**/*.ts"]
    });
    writer.write_rendered(
        &pkg_dir.join("tsconfig.json"),
        &format!("{}\n", serde_json::to_string_pretty(&tsconfig)?),
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("src/schema.d.ts"),
        "/**\n * Generated from services/api/openapi.json via `moon run contracts:generate`.\n */\nexport type paths = Record<string, never>;\n",
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("src/client.ts"),
        "import createClient, { type Client } from \"openapi-fetch\";\nimport type { paths } from \"./schema.js\";\n\nexport type ApiClient = Client<paths>;\n\nexport function createApiClient(baseUrl: string): ApiClient {\n  return createClient<paths>({ baseUrl });\n}\n",
        FileMode::Regular,
    )?;

    writer.write_rendered(
        &pkg_dir.join("moon.yml"),
        "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"typescript\"\nlayer: \"library\"\nstack: \"backend\"\ntags:\n  - \"contracts\"\n  - \"shared-ts\"\n\ntasks:\n  generate:\n    command: \"openapi-typescript ../../services/api/openapi.json -o src/schema.d.ts\"\n    deps:\n      - \"api:export-openapi\"\n    inputs:\n      - \"/services/api/openapi.json\"\n    outputs:\n      - \"src/schema.d.ts\"\n\n  typecheck:\n    command: \"tsc --noEmit\"\n    deps:\n      - \"~:generate\"\n\n  build:\n    command: \"noop\"\n    deps:\n      - \"~:generate\"\n",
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

    // Ensure services/api/moon.yml defines export-openapi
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
