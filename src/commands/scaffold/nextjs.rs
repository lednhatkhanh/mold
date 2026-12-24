//! Next.js App Router + TypeScript scaffolding.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde_json::{Map, Value, json};

use crate::cli::{ScaffoldArgs, Topology};
use crate::commands::check_upstream::PortableBaseline;

use super::moon::build_moon_root_package_json;
use super::templates::{FileMode, TemplateWriter, pkg_version_spec};

#[allow(clippy::too_many_arguments)]
pub(super) fn scaffold_nextjs(
    init_templates: &Path,
    root: &Path,
    app_root: &Path,
    project_name: &str,
    baseline: &PortableBaseline,
    node_major: u32,
    pnpm_version: &str,
    moon_version: &str,
    args: &ScaffoldArgs,
    replacements: &BTreeMap<&str, String>,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let is_monorepo = args.topology == Topology::Monorepo;
    let catalog = build_catalog(baseline, node_major, is_monorepo, moon_version, args);

    writer.write_rendered(
        &root.join(".nvmrc"),
        &format!("{node_major}\n"),
        FileMode::Regular,
    )?;
    writer.copy_template(
        &init_templates.join("oxlintrc.json.tmpl"),
        &root.join(".oxlintrc.json"),
        replacements,
        FileMode::Regular,
    )?;
    writer.copy_template(
        &init_templates.join("oxfmt.config.ts.tmpl"),
        &root.join("oxfmt.config.ts"),
        replacements,
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &root.join("knip.json"),
        &build_knip_json(
            project_name,
            is_monorepo,
            args.terraform,
            args.no_ui_starters,
            args.contracts,
        ),
        FileMode::Regular,
    )?;
    writer.copy_template(
        &init_templates.join("lefthook.yml.tmpl"),
        &root.join("lefthook.yml"),
        replacements,
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &root.join("pnpm-workspace.yaml"),
        &build_pnpm_workspace_yaml(is_monorepo, &catalog),
        FileMode::Regular,
    )?;

    if is_monorepo {
        writer.copy_template(
            &init_templates.join("tsconfig.base.json.tmpl"),
            &root.join("tsconfig.base.json"),
            replacements,
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &root.join("package.json"),
            &format!(
                "{}\n",
                serde_json::to_string_pretty(&build_moon_root_package_json(
                    project_name,
                    node_major,
                    pnpm_version
                ))?
            ),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &app_root.join("package.json"),
            &format!(
                "{}\n",
                serde_json::to_string_pretty(&build_app_package_json(
                    project_name,
                    args,
                    node_major,
                    pnpm_version,
                    false
                ))?
            ),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &app_root.join("moon.yml"),
            "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json\n$schema: \"../../.moon/cache/schemas/project.json\"\n\nlanguage: \"typescript\"\nlayer: \"application\"\nstack: \"frontend\"\ntags:\n  - \"frontend\"\n  - \"nextjs\"\n",
            FileMode::Regular,
        )?;
    } else {
        writer.write_rendered(
            &root.join("package.json"),
            &format!(
                "{}\n",
                serde_json::to_string_pretty(&build_app_package_json(
                    project_name,
                    args,
                    node_major,
                    pnpm_version,
                    true
                ))?
            ),
            FileMode::Regular,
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
        writer.copy_template(
            &init_templates.join(src_rel),
            &app_root.join(dest_rel),
            replacements,
            FileMode::Regular,
        )?;
    }

    // Root layout: wire NuqsAdapter only when `nuqs` is enabled
    writer.write_rendered(
        &app_root.join("src/app/layout.tsx"),
        &build_app_layout_tsx(project_name, args.nuqs),
        FileMode::Regular,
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
            writer.copy_template(
                &init_templates.join(src_rel),
                &app_root.join(dest_rel),
                replacements,
                FileMode::Regular,
            )?;
        }
    }

    Ok(())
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
    if args.contracts {
        catalog.insert(
            "openapi-typescript".to_owned(),
            pkg_version_spec(baseline, "openapi-typescript", "7.13.0", "latest"),
        );
        catalog.insert(
            "openapi-fetch".to_owned(),
            pkg_version_spec(baseline, "openapi-fetch", "0.17.0", "latest"),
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

fn build_knip_json(
    project_name: &str,
    is_monorepo: bool,
    has_terraform: bool,
    no_ui_starters: bool,
    has_contracts: bool,
) -> String {
    let mut app_ignore_deps = vec!["@tanstack/react-form", "es-toolkit", "react-aria"];
    if !is_monorepo {
        app_ignore_deps.push("lefthook");
    }
    if no_ui_starters {
        app_ignore_deps.push("cn");
        app_ignore_deps.push("react-aria-components");
    }
    let mut app_ignore_deps_owned: Vec<String> =
        app_ignore_deps.into_iter().map(str::to_owned).collect();
    if has_contracts {
        app_ignore_deps_owned.push(format!("@{project_name}/contracts"));
    }
    app_ignore_deps_owned.sort();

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
        let mut workspaces = Map::new();
        workspaces.insert(
            ".".to_owned(),
            json!({
                "ignoreBinaries": ignore_binaries
            }),
        );
        workspaces.insert(
            "apps/web".to_owned(),
            json!({
                "entry": entry,
                "project": project,
                "ignoreDependencies": app_ignore_deps_owned
            }),
        );
        if has_contracts {
            workspaces.insert(
                "packages/contracts".to_owned(),
                json!({
                    "project": ["src/**/*.ts"]
                }),
            );
        }
        json!({
            "$schema": "https://unpkg.com/knip@6/schema.json",
            "workspaces": Value::Object(workspaces)
        })
    } else {
        json!({
            "$schema": "https://unpkg.com/knip@6/schema.json",
            "entry": entry,
            "project": project,
            "ignoreDependencies": app_ignore_deps_owned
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
