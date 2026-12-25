//! Build-time OpenAPI -> TypeScript contracts scaffolding (`packages/contracts/` via Orval).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::commands::check_upstream::PortableBaseline;

use super::rust::build_export_openapi_bin;
use super::templates::{FileMode, TemplateWriter, pkg_version_spec};

const GENERATED_IGNORE_PATTERN: &str = "**/packages/contracts/src/generated.ts";
const LEGACY_SCHEMA_IGNORE_PATTERN: &str = "**/packages/contracts/src/schema.d.ts";

/// Resolved Rust API crate target for OpenAPI contract generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustApiTarget {
    /// Absolute path to the Rust API crate directory.
    pub dir: PathBuf,
    /// Workspace-relative POSIX path (e.g. `services/api` or `crates/tracker-api`).
    pub rel_path: String,
    /// Moon project ID (`id:` from `moon.yml` if present, otherwise directory basename).
    pub moon_project_id: String,
}

/// Resolves the Rust API crate inside a monorepo from an explicit `--api-path` override or
/// auto-detection (`services/api`, then `backend`-tagged Rust projects, then `utoipa` crates).
///
/// # Errors
///
/// Returns an error if the explicit path is invalid, no Rust API crate can be found, or multiple
/// candidate crates are ambiguous without `--api-path`.
pub fn resolve_rust_api_target(
    root: &Path,
    explicit_api_path: Option<&Path>,
) -> Result<RustApiTarget> {
    if let Some(raw) = explicit_api_path {
        let joined = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            root.join(raw)
        };
        let dir = fs::canonicalize(&joined).unwrap_or(joined);
        if !dir.join("Cargo.toml").is_file() {
            bail!(
                "no Rust Cargo.toml found at --api-path `{}` ({})",
                raw.display(),
                dir.display()
            );
        }
        return build_api_target(root, &dir);
    }

    let default_dir = root.join("services/api");
    if default_dir.join("Cargo.toml").is_file() {
        return build_api_target(root, &default_dir);
    }

    let candidates = discover_workspace_rust_crates(root);
    if candidates.is_empty() {
        bail!(
            "could not locate a Rust API crate (checked `services/api` and workspace members); pass `--api-path <path>` (e.g. `--api-path crates/my-api`)"
        );
    }

    let backend_tagged: Vec<PathBuf> = candidates
        .iter()
        .filter(|dir| moon_yml_has_backend_tag(&dir.join("moon.yml")))
        .cloned()
        .collect();

    if backend_tagged.len() == 1 {
        return build_api_target(root, &backend_tagged[0]);
    }
    if backend_tagged.len() > 1 {
        let openapi_tagged: Vec<PathBuf> = backend_tagged
            .iter()
            .filter(|dir| crate_has_openapi(dir))
            .cloned()
            .collect();
        if openapi_tagged.len() == 1 {
            return build_api_target(root, &openapi_tagged[0]);
        }
        let listed = format_candidate_list(root, &backend_tagged);
        bail!(
            "multiple `backend`-tagged Rust crates found ({listed}); pass `--api-path <path>` to choose the OpenAPI crate"
        );
    }

    let openapi_candidates: Vec<PathBuf> = candidates
        .iter()
        .filter(|dir| crate_has_openapi(dir))
        .cloned()
        .collect();
    if openapi_candidates.len() == 1 {
        return build_api_target(root, &openapi_candidates[0]);
    }
    if openapi_candidates.len() > 1 {
        let listed = format_candidate_list(root, &openapi_candidates);
        bail!(
            "multiple Rust crates define OpenAPI/utoipa ({listed}); pass `--api-path <path>` to select one"
        );
    }

    if candidates.len() == 1 {
        return build_api_target(root, &candidates[0]);
    }

    let listed = format_candidate_list(root, &candidates);
    bail!(
        "could not auto-detect which Rust crate exposes OpenAPI among ({listed}); tag the API crate with `backend` in its `moon.yml` or pass `--api-path <path>`"
    );
}

fn build_api_target(root: &Path, dir: &Path) -> Result<RustApiTarget> {
    let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let canon_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let rel = canon_dir
        .strip_prefix(&canon_root)
        .or_else(|_| dir.strip_prefix(root))
        .map_err(|_| {
            anyhow::anyhow!(
                "Rust API crate `{}` must live inside the workspace root `{}`",
                dir.display(),
                root.display()
            )
        })?;
    let rel_path = rel
        .to_string_lossy()
        .replace('\\', "/")
        .trim_matches('/')
        .to_owned();
    if rel_path.is_empty() {
        bail!("--api-path must point to a crate subdirectory inside the monorepo, not the root");
    }
    let moon_project_id = extract_moon_project_id(&canon_dir.join("moon.yml"))
        .or_else(|| {
            canon_dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "api".to_owned());

    Ok(RustApiTarget {
        dir: canon_dir,
        rel_path,
        moon_project_id,
    })
}

fn discover_workspace_rust_crates(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let root_cargo_path = root.join("Cargo.toml");
    if let Ok(raw) = fs::read_to_string(&root_cargo_path)
        && let Ok(parsed) = toml::from_str::<toml::Table>(&raw)
        && let Some(members) = parsed
            .get("workspace")
            .and_then(|w| w.get("members"))
            .and_then(toml::Value::as_array)
    {
        for entry in members.iter().filter_map(toml::Value::as_str) {
            collect_crate_pattern(root, entry, &mut dirs);
        }
    }
    for default_glob in ["services/*", "crates/*"] {
        collect_crate_pattern(root, default_glob, &mut dirs);
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

fn collect_crate_pattern(root: &Path, pattern: &str, out: &mut Vec<PathBuf>) {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        let parent = root.join(prefix);
        if let Ok(read_dir) = fs::read_dir(&parent) {
            let mut matched: Vec<PathBuf> = read_dir
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.join("Cargo.toml").is_file())
                .collect();
            matched.sort();
            for m in matched {
                if !out.contains(&m) {
                    out.push(m);
                }
            }
        }
    } else {
        let candidate = root.join(pattern);
        if candidate.is_dir() && candidate.join("Cargo.toml").is_file() && !out.contains(&candidate)
        {
            out.push(candidate);
        }
    }
}

fn moon_yml_has_backend_tag(moon_yml: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(moon_yml) else {
        return false;
    };
    let mut in_tags = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some(inline) = trimmed.strip_prefix("tags:") {
                let inline = inline.trim();
                if inline.starts_with('[') {
                    let inner = inline.trim_start_matches('[').trim_end_matches(']');
                    if inner
                        .split(',')
                        .any(|item| item.trim().trim_matches('"').trim_matches('\'') == "backend")
                    {
                        return true;
                    }
                    in_tags = false;
                } else {
                    in_tags = true;
                }
            } else {
                in_tags = false;
            }
            continue;
        }
        if in_tags
            && let Some(item) = trimmed.strip_prefix('-')
            && item.trim().trim_matches('"').trim_matches('\'') == "backend"
        {
            return true;
        }
    }
    false
}

fn extract_moon_project_id(moon_yml: &Path) -> Option<String> {
    let raw = fs::read_to_string(moon_yml).ok()?;
    for line in raw.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        if let Some(rest) = line.trim().strip_prefix("id:") {
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn crate_has_openapi(crate_dir: &Path) -> bool {
    if crate_dir.join("src/openapi.rs").is_file() {
        return true;
    }
    fs::read_to_string(crate_dir.join("Cargo.toml")).is_ok_and(|raw| raw.contains("utoipa"))
}

fn format_candidate_list(root: &Path, dirs: &[PathBuf]) -> String {
    dirs.iter()
        .map(|d| {
            d.strip_prefix(root)
                .unwrap_or(d)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Scaffolds `packages/contracts/` (Orval native Fetch client, 100% TypeScript 7 Go native)
/// and wires it to the resolved Rust API crate and `apps/web`.
///
/// # Errors
///
/// Returns an error if writing template files, backfilling `export_openapi`, or updating
/// workspace manifests fails.
pub fn scaffold_contracts(
    root: &Path,
    project_name: &str,
    api_target: &RustApiTarget,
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

    let api_rel = &api_target.rel_path;
    let api_project_id = &api_target.moon_project_id;

    writer.write_rendered(
        &pkg_dir.join("orval.config.ts"),
        &format!(
            "import {{ defineConfig }} from \"orval\";\n\nexport default defineConfig({{\n  api: {{\n    input: \"../../{api_rel}/openapi.json\",\n    output: {{\n      target: \"./src/generated.ts\",\n      client: \"fetch\",\n      override: {{\n        mutator: {{\n          path: \"./src/fetcher.ts\",\n          name: \"apiFetch\",\n        }},\n      }},\n    }},\n  }},\n}});\n"
        ),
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
        &format!(
            "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"typescript\"\nlayer: \"library\"\nstack: \"backend\"\ntags:\n  - \"contracts\"\n  - \"shared-ts\"\n\nworkspace:\n  inheritedTasks:\n    exclude:\n      - \"test\"\n      - \"test-changed\"\n\ntasks:\n  generate:\n    command: \"orval --config ./orval.config.ts\"\n    deps:\n      - \"{api_project_id}:export-openapi\"\n    inputs:\n      - \"orval.config.ts\"\n      - \"src/fetcher.ts\"\n      - \"/{api_rel}/openapi.json\"\n    outputs:\n      - \"src/generated.ts\"\n\n  typecheck:\n    command: \"tsc --noEmit\"\n    deps:\n      - \"~:generate\"\n\n  lint:\n    deps:\n      - \"~:generate\"\n\n  build:\n    command: \"noop\"\n    deps:\n      - \"~:generate\"\n\n  verify-fast:\n    command: \"noop\"\n    deps:\n      - \"~:format-check\"\n      - \"~:typecheck\"\n      - \"~:lint\"\n    options:\n      cache: false\n      mergeDeps: \"replace\"\n"
        ),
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

    // Ensure any existing web Dockerfiles copy packages/contracts/package.json & packages/contracts
    ensure_web_dockerfiles_copy_contracts(root)?;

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

    // Ensure API crate has export_openapi binary, openapi_spec(), and moon export-openapi task
    ensure_rust_openapi_export(api_target, writer)?;
    ensure_api_export_openapi_task(&api_target.dir.join("moon.yml"))?;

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

/// Ensures existing web Dockerfiles (`Dockerfile.web`, `apps/web/Dockerfile`, etc.) copy
/// `packages/contracts/package.json` and `packages/contracts` alongside `apps/web` so
/// containerized `pnpm install --frozen-lockfile` and `next build` do not break.
fn ensure_web_dockerfiles_copy_contracts(root: &Path) -> Result<()> {
    let candidates = [
        root.join("Dockerfile.web"),
        root.join("apps/web/Dockerfile"),
        root.join("docker/Dockerfile.web"),
        root.join("Dockerfile"),
    ];
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&path)?;
        if path.file_name().and_then(|n| n.to_str()) == Some("Dockerfile")
            && path.parent() == Some(root)
            && !raw.contains("apps/web")
        {
            continue;
        }
        if let Some(updated) = patch_web_dockerfile_for_contracts(&raw) {
            fs::write(&path, updated)?;
        }
    }
    Ok(())
}

fn patch_web_dockerfile_for_contracts(raw: &str) -> Option<String> {
    if dockerfile_copies_full_context(raw) {
        return None;
    }

    let has_contracts_pkg_copy = raw.lines().any(is_copy_contracts_pkg_line);
    let has_contracts_dir_copy = raw.lines().any(is_copy_contracts_dir_line);
    if has_contracts_pkg_copy && has_contracts_dir_copy {
        return None;
    }

    let mut out = Vec::new();
    let mut changed = false;
    let mut inserted_pkg = has_contracts_pkg_copy;
    let mut inserted_dir = has_contracts_dir_copy;

    for line in raw.lines() {
        out.push(line.to_owned());
        if !inserted_pkg && let Some(flags) = parse_web_copy_flags(line, WebCopyKind::PackageJson) {
            out.push(format!(
                "COPY {flags}packages/contracts/package.json ./packages/contracts/package.json"
            ));
            inserted_pkg = true;
            changed = true;
        } else if !inserted_dir
            && let Some(flags) = parse_web_copy_flags(line, WebCopyKind::Directory)
        {
            out.push(format!(
                "COPY {flags}packages/contracts ./packages/contracts"
            ));
            inserted_dir = true;
            changed = true;
        }
    }

    if !changed {
        return None;
    }
    let mut rendered = out.join("\n");
    if raw.ends_with('\n') {
        rendered.push('\n');
    }
    Some(rendered)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebCopyKind {
    PackageJson,
    Directory,
}

fn dockerfile_copies_full_context(raw: &str) -> bool {
    raw.lines().any(|line| {
        let Some((flags, args)) = parse_copy_instruction(line) else {
            return false;
        };
        if flags.iter().any(|f| f.starts_with("--from=")) {
            return false;
        }
        args.len() >= 2
            && args[..args.len() - 1]
                .iter()
                .any(|src| matches!(*src, "." | "./"))
    })
}

fn is_copy_contracts_pkg_line(line: &str) -> bool {
    let Some((flags, args)) = parse_copy_instruction(line) else {
        return false;
    };
    if flags.iter().any(|f| f.starts_with("--from=")) || args.len() < 2 {
        return false;
    }
    args[..args.len() - 1].iter().any(|src| {
        let norm = src.trim_start_matches("./");
        norm == "packages/contracts/package.json"
            || norm == "packages/contracts"
            || norm == "packages/contracts/"
            || norm == "packages"
            || norm == "packages/"
    })
}

fn is_copy_contracts_dir_line(line: &str) -> bool {
    let Some((flags, args)) = parse_copy_instruction(line) else {
        return false;
    };
    if flags.iter().any(|f| f.starts_with("--from=")) || args.len() < 2 {
        return false;
    }
    args[..args.len() - 1].iter().any(|src| {
        let norm = src.trim_start_matches("./");
        norm == "packages/contracts"
            || norm == "packages/contracts/"
            || norm == "packages"
            || norm == "packages/"
    })
}

fn parse_web_copy_flags(line: &str, kind: WebCopyKind) -> Option<String> {
    let (flags, args) = parse_copy_instruction(line)?;
    if flags.iter().any(|f| f.starts_with("--from=")) || args.len() < 2 {
        return None;
    }
    let matches_kind = args[..args.len() - 1].iter().any(|src| {
        let norm = src.trim_start_matches("./");
        match kind {
            WebCopyKind::PackageJson => norm == "apps/web/package.json",
            WebCopyKind::Directory => norm == "apps/web" || norm == "apps/web/",
        }
    });
    if !matches_kind {
        return None;
    }
    if flags.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{} ", flags.join(" ")))
    }
}

fn parse_copy_instruction(line: &str) -> Option<(Vec<&str>, Vec<&str>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let mut parts = trimmed.split_whitespace();
    let kw = parts.next()?;
    if !kw.eq_ignore_ascii_case("COPY") {
        return None;
    }
    let mut flags = Vec::new();
    let mut args = Vec::new();
    for tok in parts {
        if args.is_empty() && tok.starts_with("--") {
            flags.push(tok);
        } else {
            args.push(tok);
        }
    }
    Some((flags, args))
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

fn ensure_rust_openapi_export(
    api_target: &RustApiTarget,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let api_dir = &api_target.dir;
    let api_rel = &api_target.rel_path;
    let cargo_path = api_dir.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Ok(());
    }

    let cargo_raw = fs::read_to_string(&cargo_path)?;
    let crate_name = toml::from_str::<toml::Table>(&cargo_raw)
        .ok()
        .and_then(|v| v.get("package")?.get("name")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| api_target.moon_project_id.clone());
    let crate_ident = crate_name.replace('-', "_");

    let export_bin_path = api_dir.join("src/bin/export_openapi.rs");
    if !export_bin_path.is_file() {
        writer.write_rendered(
            &export_bin_path,
            &build_export_openapi_bin(&crate_ident),
            FileMode::Regular,
        )?;
    }

    // Verify <api_rel>/src/openapi.rs exposes `pub fn openapi_spec()` (auto-upgrade unmodified v2.0-v2.2 templates)
    let openapi_rs = api_dir.join("src/openapi.rs");
    if openapi_rs.is_file() {
        let raw = fs::read_to_string(&openapi_rs)?;
        if !raw.contains("fn openapi_spec") {
            if let Some(upgraded) = upgrade_legacy_openapi_rs(&raw) {
                writer.write_rendered_force(&openapi_rs, &upgraded, FileMode::Regular)?;
            } else {
                bail!(
                    "{api_rel}/src/openapi.rs does not define `pub fn openapi_spec() -> utoipa::openapi::OpenApi`. Add `openapi_spec()` (without requiring AppState/PgPool) and re-run `mold add contracts`."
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
    let yaml = fs::read_to_string(api_moon_path)?;
    if yaml.contains("export-openapi:") {
        return Ok(());
    }

    let task_block = "  export-openapi:\n    command: \"cargo run --bin export_openapi -- openapi.json\"\n    inputs:\n      - \"Cargo.toml\"\n      - \"src/**/*\"\n    outputs:\n      - \"openapi.json\"\n    options:\n      mutex: \"cargo-target\"";

    let mut lines: Vec<String> = yaml.lines().map(str::to_owned).collect();
    if let Some(tasks_idx) = lines.iter().position(|l| l.trim() == "tasks:") {
        let mut insert_at = lines.len();
        for (idx, line) in lines.iter().enumerate().skip(tasks_idx + 1) {
            let trimmed = line.trim();
            if !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && !line.starts_with(' ')
                && !line.starts_with('\t')
            {
                insert_at = idx;
                break;
            }
        }
        let mut block_lines = Vec::new();
        if insert_at > tasks_idx + 1 && !lines[insert_at - 1].trim().is_empty() {
            block_lines.push(String::new());
        }
        block_lines.extend(task_block.lines().map(str::to_owned));
        if insert_at < lines.len() && !lines[insert_at].trim().is_empty() {
            block_lines.push(String::new());
        }
        lines.splice(insert_at..insert_at, block_lines);
    } else {
        if !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("tasks:".to_owned());
        lines.extend(task_block.lines().map(str::to_owned));
    }

    let mut rendered = lines.join("\n");
    rendered.push('\n');
    fs::write(api_moon_path, rendered)?;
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
