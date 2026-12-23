//! Moon monorepo workspace, toolchain, `.prototools`, and task scaffolding.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use crate::cli::Stack;

use super::templates::{FileMode, TemplateWriter};

#[allow(clippy::too_many_arguments)]
pub(super) fn scaffold_moon(
    init_templates: &Path,
    root: &Path,
    unique_stacks: &[Stack],
    moon_version: &str,
    node_version: &str,
    pnpm_version: &str,
    rust_version: &str,
    has_terraform: bool,
    replacements: &BTreeMap<&str, String>,
    writer: &mut TemplateWriter,
) -> Result<()> {
    writer.copy_template(
        &init_templates.join("moon/workspace.yml.tmpl"),
        &root.join(".moon/workspace.yml"),
        replacements,
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &root.join(".moon/toolchains.yml"),
        &build_moon_toolchains_yml(unique_stacks, node_version, pnpm_version, rust_version),
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &root.join(".prototools"),
        &build_prototools(
            unique_stacks,
            moon_version,
            node_version,
            pnpm_version,
            rust_version,
        ),
        FileMode::Regular,
    )?;
    writer.copy_template(
        &init_templates.join("moon/dockerignore.tmpl"),
        &root.join(".dockerignore"),
        replacements,
        FileMode::Regular,
    )?;

    if unique_stacks.contains(&Stack::Nextjs) {
        writer.copy_template(
            &init_templates.join("moon/tasks-typescript.yml.tmpl"),
            &root.join(".moon/tasks/typescript.yml"),
            replacements,
            FileMode::Regular,
        )?;
        writer.copy_template(
            &init_templates.join("moon/tasks-nextjs.yml.tmpl"),
            &root.join(".moon/tasks/tag-nextjs.yml"),
            replacements,
            FileMode::Regular,
        )?;
    }
    if unique_stacks.contains(&Stack::Rust) {
        writer.copy_template(
            &init_templates.join("moon/tasks-rust.yml.tmpl"),
            &root.join(".moon/tasks/rust.yml"),
            replacements,
            FileMode::Regular,
        )?;
        writer.copy_template(
            &init_templates.join("moon/tasks-rust-backend.yml.tmpl"),
            &root.join(".moon/tasks/tag-backend.yml"),
            replacements,
            FileMode::Regular,
        )?;
    }
    if has_terraform {
        writer.copy_template(
            &init_templates.join("moon/tasks-terraform.yml.tmpl"),
            &root.join(".moon/tasks/tag-terraform.yml"),
            replacements,
            FileMode::Regular,
        )?;
    }
    Ok(())
}

pub(super) fn build_moon_root_package_json(
    project_name: &str,
    node_major: u32,
    pnpm_version: &str,
) -> Value {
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
