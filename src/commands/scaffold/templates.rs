//! Shared template writing, version formatting, runtime detection, and `AGENTS.md` composition.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use regex::Regex;

use crate::cli::{ScaffoldArgs, Stack, Topology};
use crate::commands::check_upstream::PortableBaseline;

/// Controls whether existing destination files are preserved or overwritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Preserve existing files and record them as skipped.
    SkipExisting,
    /// Overwrite existing files.
    Overwrite,
}

impl WriteMode {
    /// Converts a CLI `--force` flag into a [`WriteMode`].
    #[must_use]
    pub const fn from_force(force: bool) -> Self {
        if force {
            Self::Overwrite
        } else {
            Self::SkipExisting
        }
    }
}

/// Controls file permissions on Unix targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    /// Standard readable/writable file.
    Regular,
    /// Executable script (`0o755` on Unix).
    Executable,
}

/// Accumulates written and skipped template files for a scaffold or add run.
#[derive(Debug)]
pub struct TemplateWriter {
    mode: WriteMode,
    written: Vec<PathBuf>,
    skipped: Vec<PathBuf>,
}

impl TemplateWriter {
    /// Creates a new [`TemplateWriter`] with the given overwrite policy.
    #[must_use]
    pub const fn new(mode: WriteMode) -> Self {
        Self {
            mode,
            written: Vec::new(),
            skipped: Vec::new(),
        }
    }

    /// Copies a template file, substitutes tokens, and writes it to `dest`.
    ///
    /// # Errors
    ///
    /// Returns an error if reading or writing fails.
    pub fn copy_template(
        &mut self,
        src: &Path,
        dest: &Path,
        replacements: &BTreeMap<&str, String>,
        file_mode: FileMode,
    ) -> Result<()> {
        copy_template(
            src,
            dest,
            replacements,
            self.mode,
            file_mode,
            &mut self.written,
            &mut self.skipped,
        )
    }

    /// Writes already-rendered `content` to `dest`.
    ///
    /// # Errors
    ///
    /// Returns an error if creating parent directories or writing fails.
    pub fn write_rendered(
        &mut self,
        dest: &Path,
        content: &str,
        file_mode: FileMode,
    ) -> Result<()> {
        write_rendered(
            dest,
            content,
            self.mode,
            file_mode,
            &mut self.written,
            &mut self.skipped,
        )
    }

    /// Writes `content` to `dest`, always overwriting even when the writer defaults to skipping.
    ///
    /// # Errors
    ///
    /// Returns an error if creating parent directories or writing fails.
    pub fn write_rendered_force(
        &mut self,
        dest: &Path,
        content: &str,
        file_mode: FileMode,
    ) -> Result<()> {
        write_rendered(
            dest,
            content,
            WriteMode::Overwrite,
            file_mode,
            &mut self.written,
            &mut self.skipped,
        )
    }

    /// Consumes the writer and returns `(written, skipped)`.
    #[must_use]
    pub fn into_parts(self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        (self.written, self.skipped)
    }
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
    write_mode: WriteMode,
    file_mode: FileMode,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut content =
        fs::read_to_string(src).with_context(|| format!("reading template {}", src.display()))?;
    for (token, value) in replacements {
        content = content.replace(token, value);
    }
    write_rendered(dest, &content, write_mode, file_mode, written, skipped)
}

/// Writes `content` to `dest`, skipping if it already exists unless `write_mode` is [`WriteMode::Overwrite`].
///
/// # Errors
///
/// Returns an error if creating directories, writing, or setting permissions fails.
pub fn write_rendered(
    dest: &Path,
    content: &str,
    write_mode: WriteMode,
    file_mode: FileMode,
    written: &mut Vec<PathBuf>,
    skipped: &mut Vec<PathBuf>,
) -> Result<()> {
    if write_mode == WriteMode::SkipExisting && dest.exists() {
        skipped.push(dest.to_path_buf());
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, content)?;
    if file_mode == FileMode::Executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dest, fs::Permissions::from_mode(0o755))?;
        }
    }
    written.push(dest.to_path_buf());
    Ok(())
}

/// Returns `true` if `.agents/hooks.json` has `"pre-tool-safety-guard"` enabled.
#[must_use]
pub fn is_safety_guard_enabled(raw: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    val.get("pre-tool-safety-guard")
        .and_then(|g| g.get("enabled"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// Sets `"enabled"` on `"pre-tool-safety-guard"` in a rendered `hooks.json` string.
#[must_use]
pub fn set_safety_guard_enabled(raw: &str, enabled: bool) -> String {
    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return raw.to_owned();
    };
    if let Some(guard) = val
        .get_mut("pre-tool-safety-guard")
        .and_then(serde_json::Value::as_object_mut)
    {
        guard.insert("enabled".to_owned(), serde_json::Value::Bool(enabled));
    }
    serde_json::to_string_pretty(&val)
        .map(|s| format!("{s}\n"))
        .unwrap_or_else(|_| raw.to_owned())
}

/// Merges Mold's managed hook blocks into an existing `.agents/hooks.json` string while preserving
/// third-party/custom hook entries (such as Loom's `"loom-git-guard"`).
#[must_use]
pub fn merge_managed_hooks(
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

    if !has_custom && (cleanup_legacy || legacy_keys.is_empty()) {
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

pub(super) fn compose_agents_md(
    args: &ScaffoldArgs,
    stacks: &[Stack],
    nextjs_template: &str,
) -> String {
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
    if args.compose {
        stack_labels.push("Docker Compose");
    }
    if args.terraform {
        stack_labels.push("GCP Terraform (setup + teardown)");
    }

    let mut sections = vec![
        "# Project Guidelines (Mold v3.1)".to_owned(),
        String::new(),
        format!(
            "This project follows **Mold v3.1** standards ({}).",
            stack_labels.join(" · ")
        ),
    ];

    if has_moon {
        sections.push(
            "\n## Monorepo Orchestration (Moon)\n- Task runner: **Moon** (`.moon/workspace.yml`, `.moon/toolchains.yml`, `.moon/tasks/*.yml`).\n- Fast inner loop: `moon run :verify-fast --affected`\n- Full verification: `moon run :verify-fast` and `moon run :build :test`\n- Inspect resolved config: `moon project <id> --json`, `moon task <project>:<task> --json`, `moon query affected`\n- Respect `.moon/workspace.yml` tag boundaries (`frontend`, `backend`, `infra`).".to_owned(),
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
            "\n## Rust Backend Standards\n- **Edition & layout:** Latest Rust edition (`2024`). Use **named module files** (`src/routes.rs` + `src/routes/health.rs`) configured via `clippy::mod_module_files = \"deny\"`.\n- **Commands:**\n  - Fast check: `{fast_cmd}`\n  - Full tests: `{test_cmd}`\n- **Core crates:** `axum`, `tokio`, `tower-http`, `jiff`, `utoipa` + `utoipa-axum` + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json`), `bon`, `thiserror`, `anyhow`, `tracing`, `secrecy`, `uuid` v7."
        );
        if args.rust_db {
            rust_sec.push_str("\n- **Database:** `sqlx` (`tls-rustls` + `postgres` + `migrate`) + `jiff-sqlx` + `testcontainers-modules` Postgres integration tests.");
        }
        if args.rust_cache {
            rust_sec.push_str(
                "\n- **Cache:** `moka::future::Cache` in `AppState` with explicit capacity & TTL.",
            );
        }
        rust_sec.push_str("\n- **Lint & safety hygiene:** Zero `unwrap()` outside tests, zero `print!`/`dbg!`/`todo!` in app code, `unsafe_code = \"forbid\"` (if FFI/low-level work requires `unsafe`, relax only that crate to `\"deny\"`, keep one op per block, and explain invariants with `// SAFETY:`), and `cargo deny check` via `deny.toml` (wired into Moon `backend` `:verify-fast`). Reuse global `rust-best-practices` and `rust-review` skills.");
        if has_moon {
            rust_sec.push_str("\n- **Multi-crate workspaces (`crates/*`):** Tag library crates `layer: \"library\"` + `tags: [\"shared-rust\"]` and runnable services `layer: \"application\"` + `tags: [\"backend\"]` (`.moon/tasks/rust.yml` uses `mutex: \"cargo-target\"` and auto-prefers `cargo-nextest` when installed).");
        }
        sections.push(rust_sec);
    }

    if args.compose {
        sections.push(
            "\n## Local Dev Services (`compose.yaml`)\n- Start ephemeral Postgres/Valkey services with `docker compose up -d` (defaults in `.env.example`, pinned image tags + native healthchecks).\n- Follow global `docker-compose-patterns` and `docker-destructive-guardrails`; never run `docker compose down -v` or `docker volume rm/prune` without explicit user confirmation.".to_owned(),
        );
    }

    if args.terraform {
        sections.push(
            "\n## GCP Terraform (`infra/gcp/`)\n- Follow global `terraform-style-guide`, `terraform-test`, and `gcloud` skills.\n- Offline unit tests: `terraform init -backend=false && terraform validate && terraform test` (uses `mock_provider \"google\" {}` — zero GCP credentials needed).\n- **Setup & Teardown:** Use `infra/gcp/scripts/setup.sh` and two-phase `infra/gcp/scripts/teardown.sh`.\n- **Guardrails:** Never commit `*.tfstate*`, `*.tfplan`, or real `terraform.tfvars`. Keep `disable_on_destroy = false` on `google_project_service`. Never run `terraform apply` or `teardown.sh` without explicit user approval.".to_owned(),
        );
    }

    // Progressive mid-project capability escalation table
    sections.push(
        "\n## Progressive Capability Escalation (Mold)\nApply matching Mold skills (`mold-add-*`, `mold-audit`) automatically without waiting for the user to name a skill. When a new feature requires an opt-in capability not yet wired into this repo, confirm briefly and run `~/.gemini/config/plugins/mold/bin/mold add <capability> --target . --install` instead of hand-assembling boilerplate:\n- `nuqs` — URL search-param state (`NuqsAdapter`)\n- `drizzle` / `auth` / `query` — Next.js Postgres ORM, Better Auth, TanStack Query v5\n- `rust-db` / `rust-cache` — Rust `sqlx` + `jiff-sqlx` + Testcontainers Postgres / `moka` cache\n- `contracts` — Build-time Rust OpenAPI → TypeScript Fetch client via Orval (`packages/contracts/`)\n- `compose` — Local dev `compose.yaml` (Postgres + optional `--redis` Valkey)\n- `terraform` — GCP Cloud Run v2 + optional Cloud SQL (`infra/gcp/`)\n- `safety-hooks` — Enable opt-in `PreToolUse` destructive-command confirmation guard".to_owned(),
    );

    if !has_next {
        sections.push(
            "\n## Ask vs. Decide\n- **Decide autonomously:** Changes within task scope, focused unit/Testcontainers tests, running format/clippy/validate/mock tests, local refactors.\n- **Ask first:** New crates/dependencies (`mold add ...`), destructive SQL migrations, breaking OpenAPI changes, `terraform apply` / `teardown.sh`, or weakening test assertions.".to_owned(),
        );
    }

    format!("{}\n", sections.join("\n"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::check_upstream::{CrateSnapshot, NodeLtsSnapshot, PackageSnapshot};

    fn dummy_baseline() -> PortableBaseline {
        let mut packages = BTreeMap::new();
        packages.insert(
            "next".to_owned(),
            PackageSnapshot {
                name: "next".to_owned(),
                pinned_unstable: Some(false),
                versions: BTreeMap::from([("latest".to_owned(), "16.5.3".to_owned())]),
                quarantined: BTreeMap::new(),
                pnpm_skills: None,
                error: None,
            },
        );
        packages.insert(
            "oxfmt".to_owned(),
            PackageSnapshot {
                name: "oxfmt".to_owned(),
                pinned_unstable: Some(true),
                versions: BTreeMap::from([("latest".to_owned(), "0.85.0".to_owned())]),
                quarantined: BTreeMap::new(),
                pnpm_skills: None,
                error: None,
            },
        );
        packages.insert(
            "drizzle-orm".to_owned(),
            PackageSnapshot {
                name: "drizzle-orm".to_owned(),
                pinned_unstable: Some(true),
                versions: BTreeMap::from([
                    ("latest".to_owned(), "0.45.4".to_owned()),
                    ("rc".to_owned(), "1.0.0-rc.6".to_owned()),
                ]),
                quarantined: BTreeMap::new(),
                pnpm_skills: None,
                error: None,
            },
        );
        let mut crates = BTreeMap::new();
        crates.insert(
            "axum".to_owned(),
            CrateSnapshot {
                name: "axum".to_owned(),
                version: Some("0.8.9".to_owned()),
                watched_features: None,
                error: None,
            },
        );
        crates.insert(
            "jiff".to_owned(),
            CrateSnapshot {
                name: "jiff".to_owned(),
                version: Some("1.1.1".to_owned()),
                watched_features: None,
                error: None,
            },
        );
        PortableBaseline {
            generated_at: "2026-12-23T00:00:00Z".to_owned(),
            node_lts: NodeLtsSnapshot {
                url: String::new(),
                version: Some("v26.15.1".to_owned()),
                major: Some(26),
                codename: None,
                date: None,
                error: None,
            },
            rust_stable: None,
            terraform: None,
            packages,
            crates,
            docs: BTreeMap::new(),
            skill_repos: BTreeMap::new(),
        }
    }

    #[test]
    fn formats_npm_and_cargo_version_specs_and_project_names() {
        let baseline = dummy_baseline();
        assert_eq!(
            pkg_version_spec(&baseline, "next", "16.0.0", "latest"),
            "^16.5.3"
        );
        assert_eq!(
            pkg_version_spec(&baseline, "oxfmt", "0.80.0", "latest"),
            "0.85.0"
        );
        assert_eq!(
            pkg_version_spec(&baseline, "drizzle-orm", "0.45.0", "rc"),
            "1.0.0-rc.6"
        );
        assert_eq!(crate_major_minor(&baseline, "axum", "0.7"), "0.8");
        assert_eq!(crate_major_minor(&baseline, "jiff", "1"), "1");
        assert_eq!(crate_major_minor(&baseline, "unknown", "2"), "2");

        assert_eq!(
            resolve_project_name(Path::new("/tmp/My App__Name!"), None),
            "my-app-name"
        );
        assert_eq!(
            resolve_project_name(Path::new("/tmp/ignored"), Some("  Custom_API  ")),
            "custom-api"
        );
        assert_eq!(
            resolve_project_name(Path::new("/tmp/---"), None),
            "mold-app"
        );
    }
}
