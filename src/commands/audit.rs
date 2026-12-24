//! Stack-auto-detecting repository auditor (`mold audit`).

mod harness;
mod nextjs;
mod rust;
mod terraform;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cli::AuditArgs;

pub(crate) use terraform::discover_terraform_roots;

const IGNORE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".next",
    "out",
    "dist",
    "coverage",
    ".turbo",
    ".moon",
    ".agents",
    "target",
    ".terraform",
];

/// Audit finding severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    /// Must be fixed (security, boundary, or compatibility bug).
    Critical,
    /// Strongly recommended Mold v2.3 standard.
    Recommended,
    /// Cleanliness / hygiene improvement.
    Hygiene,
}

/// A single audit finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditFinding {
    /// Finding severity.
    pub severity: AuditSeverity,
    /// Finding category (e.g. `skills`, `monorepo`, `rust`, `terraform`).
    pub category: String,
    /// Human-readable description and remediation guidance.
    pub message: String,
    /// Optional workspace-relative file path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// Counts grouped by severity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditCounts {
    /// Critical findings count.
    pub critical: usize,
    /// Recommended findings count.
    pub recommended: usize,
    /// Hygiene findings count.
    pub hygiene: usize,
}

/// Complete audit report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    /// Canonical project root path.
    pub project_root: String,
    /// Summary counts by severity.
    pub counts: AuditCounts,
    /// Detailed findings.
    pub findings: Vec<AuditFinding>,
}

/// Runs `mold audit`.
///
/// # Errors
///
/// Returns an error if serialization fails.
pub fn run(args: &AuditArgs) -> Result<()> {
    let report = audit_project(&args.project);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", format_markdown(&report));
    }
    Ok(())
}

/// Audits `project_path` across all auto-detected stacks.
#[must_use]
pub fn audit_project(project_path: &Path) -> AuditReport {
    let project_root =
        fs::canonicalize(project_path).unwrap_or_else(|_| project_path.to_path_buf());
    let mut findings: Vec<AuditFinding> = Vec::new();

    // Auto-detect active stacks
    let has_js = project_root.join("package.json").is_file()
        || project_root.join("apps/web/package.json").is_file();
    let has_moon = project_root.join(".moon/workspace.yml").is_file();
    let has_legacy_turbo =
        project_root.join("turbo.json").is_file() || project_root.join("turbo.jsonc").is_file();
    let rust_root = if project_root.join("services/api/Cargo.toml").is_file() {
        Some(project_root.join("services/api"))
    } else if project_root.join("Cargo.toml").is_file() {
        Some(project_root.clone())
    } else {
        None
    };
    let tf_roots = discover_terraform_roots(&project_root);

    // 1. Antigravity skills, harness, and Moon/Turborepo checks
    harness::audit_harness(&project_root, has_moon, has_legacy_turbo, &mut findings);

    // 2. Next.js / TypeScript checks
    if has_js {
        nextjs::audit_nextjs(&project_root, &mut findings);
    }

    // 3. Rust backend checks
    if let Some(r_root) = rust_root {
        rust::audit_rust(&project_root, &r_root, &mut findings);
    }

    // 4. GCP Terraform checks
    for t_root in &tf_roots {
        terraform::audit_terraform(&project_root, t_root, &mut findings);
    }

    let counts = AuditCounts {
        critical: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Critical)
            .count(),
        recommended: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Recommended)
            .count(),
        hygiene: findings
            .iter()
            .filter(|f| f.severity == AuditSeverity::Hygiene)
            .count(),
    };

    AuditReport {
        project_root: project_root.display().to_string(),
        counts,
        findings,
    }
}

pub(super) fn read_json(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw)
        .ok()
        .or_else(|| serde_json::from_str(&strip_jsonc(&raw)).ok())
}

/// Strips `//` and `/* ... */` comments (outside string literals) and trailing commas so
/// real-world JSONC configs (`tsconfig.json`, `.oxlintrc.json`) parse cleanly.
fn strip_jsonc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            no_comments.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        no_comments.push(ch);
        i += 1;
    }

    // Remove trailing commas before `}` or `]` outside strings.
    let nc: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(nc.len());
    let mut j = 0usize;
    in_string = false;
    escaped = false;
    while j < nc.len() {
        let ch = nc[j];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            j += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            j += 1;
            continue;
        }
        if ch == ',' {
            let mut k = j + 1;
            while k < nc.len() && nc[k].is_whitespace() {
                k += 1;
            }
            if k < nc.len() && matches!(nc[k], '}' | ']') {
                j += 1;
                continue;
            }
        }
        out.push(ch);
        j += 1;
    }
    out
}

pub(super) fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_recursive(dir, &mut out);
    out.sort();
    out
}

fn walk_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(s) = name.to_str()
            && IGNORE_DIRS.contains(&s)
        {
            continue;
        }
        let path = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                walk_recursive(&path, out);
            } else if ft.is_file() {
                out.push(path);
            }
        }
    }
}

pub(super) fn rel_str(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() { ".".to_owned() } else { s }
}

fn format_markdown(report: &AuditReport) -> String {
    let mut lines = vec![
        "# Mold v2.3 Automated Audit Report".to_owned(),
        String::new(),
        format!("- **Project:** `{}`", report.project_root),
        format!(
            "- **Findings:** {} Critical · {} Recommended · {} Hygiene",
            report.counts.critical, report.counts.recommended, report.counts.hygiene
        ),
        String::new(),
    ];

    for (severity, title) in [
        (AuditSeverity::Critical, "Critical"),
        (AuditSeverity::Recommended, "Recommended"),
        (AuditSeverity::Hygiene, "Hygiene"),
    ] {
        let group: Vec<&AuditFinding> = report
            .findings
            .iter()
            .filter(|f| f.severity == severity)
            .collect();
        if group.is_empty() {
            continue;
        }
        lines.push(format!("## {title} ({})", group.len()));
        for item in group {
            let loc = item
                .file
                .as_deref()
                .map(|f| format!(" (`{f}`)"))
                .unwrap_or_default();
            lines.push(format!("- **[{}]** {}{loc}", item.category, item.message));
        }
        lines.push(String::new());
    }

    if report.findings.is_empty() {
        lines.push("All automated Mold v2.3 checks passed with zero findings.".to_owned());
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_v1_migration_remnants_and_allows_third_party_crates() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        // Moon workspace + missing debug-task + legacy turborepo skill
        fs::create_dir_all(root.join(".moon")).expect("moon dir");
        fs::write(root.join(".moon/workspace.yml"), "projects:\n  globs: []\n").expect("ws");
        fs::write(
            root.join(".moon/toolchains.yml"),
            "node:\n  version: \"26\"\n",
        )
        .expect("tc");
        fs::create_dir_all(root.join(".agents/skills/turborepo")).expect("turbo skill");
        fs::write(
            root.join(".agents/skills/turborepo/SKILL.md"),
            "---\nname: turborepo\n---\n",
        )
        .expect("turbo skill md");

        // Legacy Node hooks
        fs::create_dir_all(root.join(".agents/hooks")).expect("hooks dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"PostToolUse":[{"command":"node ./hooks/post-edit.ts"}]}"#,
        )
        .expect("hooks.json");
        fs::write(root.join(".agents/hooks/on-stop.ts"), "export {};\n").expect("on-stop");

        // Stale .turbo reference in .oxlintrc.json
        fs::write(
            root.join(".oxlintrc.json"),
            r#"{"ignorePatterns": ["**/.turbo/**"]}"#,
        )
        .expect("oxlint");

        // Multi-crate Rust workspace with edition.workspace = true, chrono, and mod.rs
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.package]\nedition = \"2024\"\n[workspace.lints.clippy]\nmod_module_files = \"deny\"\n",
        )
        .expect("root cargo");
        fs::create_dir_all(root.join("crates/core/src/sub")).expect("core src");
        fs::write(
            root.join("crates/core/Cargo.toml"),
            "[package]\nname = \"core\"\nedition.workspace = true\n[dependencies]\nchrono = \"0.4\"\n",
        )
        .expect("core cargo");
        fs::write(root.join("crates/core/src/sub/mod.rs"), "").expect("mod.rs");

        // Terraform in terraform/ with gitignored terraform.tfvars
        fs::write(root.join(".gitignore"), "*.tfvars\n*.tfstate\n").expect("gitignore");
        fs::create_dir_all(root.join("terraform")).expect("tf dir");
        fs::write(root.join("terraform/terraform.tf"), "terraform {}\n").expect("tf");
        fs::write(root.join("terraform/terraform.tfvars"), "secret = \"x\"\n").expect("tfvars");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();

        assert!(
            msgs.iter()
                .any(|m| m.contains("Legacy Node.js hook commands")),
            "expected legacy hooks.json finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("Legacy Mold v1.x Node hook script")),
            "expected legacy .agents/hooks/on-stop.ts finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Legacy Turborepo skill")),
            "expected legacy turborepo skill finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("debug-task")),
            "expected missing debug-task skill finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Stale Turborepo")),
            "expected stale .turbo finding, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("Disallowed crate")),
            "third-party crates like chrono must not be hard-banned, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("Found `mod.rs`")),
            "mod.rs should be handled by clippy lints rather than a Critical audit hard-ban, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("edition = \"2024\"")),
            "edition.workspace = true with workspace.package.edition = 2024 should pass, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("scripts/setup.sh")),
            "expected terraform/ auto-detection to run audit_terraform, got: {msgs:?}"
        );
        assert!(
            !msgs
                .iter()
                .any(|m| m.contains("Never commit terraform.tfstate")),
            "gitignored terraform.tfvars must not false-positive, got: {msgs:?}"
        );
    }

    #[test]
    fn allows_third_party_js_packages_while_enforcing_security_and_architecture_boundaries() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::write(
            root.join("package.json"),
            r##"{
              "name": "app",
              "type": "module",
              "packageManager": "pnpm@12.30.1",
              "imports": { "#/*": "./src/*" },
              "dependencies": {
                "zustand": "^5.0.0",
                "clsx": "^2.1.1",
                "date-fns": "^4.1.0",
                "@radix-ui/react-dialog": "^1.1.0"
              }
            }"##,
        )
        .expect("pkg");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "minimumReleaseAge: 1440\n",
        )
        .expect("ws");
        fs::write(root.join(".oxlintrc.json"), "{}\n").expect("oxlint");
        fs::write(root.join("oxfmt.config.ts"), "export default {};\n").expect("oxfmt");
        fs::write(
            root.join("next.config.ts"),
            "export default { reactCompiler: true, cacheComponents: true };\n",
        )
        .expect("next.config");
        fs::write(
            root.join("tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"noUncheckedIndexedAccess":true,"exactOptionalPropertyTypes":true,"verbatimModuleSyntax":true,"erasableSyntaxOnly":true,"noImplicitOverride":true,"noImplicitReturns":true,"noFallthroughCasesInSwitch":true,"noPropertyAccessFromIndexSignature":true,"useUnknownInCatchVariables":true,"isolatedModules":true,"noUncheckedSideEffectImports":true,"allowImportingTsExtensions":true}}"#,
        )
        .expect("tsconfig");

        // Valid AGENTS.md & hooks.json
        fs::write(root.join("AGENTS.md"), "# Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents")).expect("agents dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"a":"mold hook post-edit","b":"mold hook on-stop"}"#,
        )
        .expect("hooks");

        // Source files: third-party cast should NOT be flagged, while real boundaries MUST be flagged
        fs::create_dir_all(root.join("src/server")).expect("server dir");
        fs::create_dir_all(root.join("src/features/billing")).expect("billing");
        fs::create_dir_all(root.join("src/app")).expect("app");
        fs::write(
            root.join("src/server/db.ts"),
            "export const x = {} as unknown as string;\n",
        )
        .expect("db.ts");
        fs::write(
            root.join("src/features/billing/view.ts"),
            "import { y } from '#/features/auth/internal.ts';\nexport const z = y;\n",
        )
        .expect("view.ts");
        fs::write(
            root.join("src/app/page.tsx"),
            "export const dynamic = 'force-dynamic';\nexport default function Page() { return null; }\n",
        )
        .expect("page.tsx");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();

        assert!(
            !msgs.iter().any(|m| m.contains("Disallowed dependency")),
            "third-party packages must not be hard-banned, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("as unknown as")),
            "as unknown as must not be hard-banned in audit, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("server-only")),
            "missing import server-only must still be flagged, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("Cross-feature deep import")),
            "cross-feature deep import must still be flagged, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("force-dynamic")),
            "force-dynamic under cacheComponents must still be flagged, got: {msgs:?}"
        );
    }

    #[test]
    fn detects_unscoped_es_toolkit_maintainer_skills_and_stale_skills_lock_entries() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::write(root.join("AGENTS.md"), "# Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents")).expect("agents dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"a":"mold hook post-edit","b":"mold hook on-stop"}"#,
        )
        .expect("hooks");

        // Unscoped es-toolkit maintainer skill on disk
        fs::create_dir_all(root.join(".agents/skills/pr-review")).expect("pr-review");
        fs::write(
            root.join(".agents/skills/pr-review/SKILL.md"),
            "---\nname: pr-review\n---\nReview es-toolkit pull requests.\n",
        )
        .expect("pr-review md");

        // Legitimate es-toolkit consumer skill on disk
        fs::create_dir_all(root.join(".agents/skills/guide")).expect("guide");
        fs::write(
            root.join(".agents/skills/guide/SKILL.md"),
            "---\nname: guide\n---\nes-toolkit usage guide.\n",
        )
        .expect("guide md");

        // User's own custom `release` skill (unrelated to es-toolkit) -> must NOT false-positive
        fs::create_dir_all(root.join(".agents/skills/release")).expect("custom release");
        fs::write(
            root.join(".agents/skills/release/SKILL.md"),
            "---\nname: release\n---\nCut our internal app release.\n",
        )
        .expect("custom release md");

        // skills-lock.json with stale `turborepo`, stale `issue-label` (already deleted from disk),
        // orphaned `removed-skill`, plus valid `guide`
        fs::write(
            root.join("skills-lock.json"),
            r#"{
  "version": 2,
  "skills": {
    "guide": {
      "source": "toss/es-toolkit",
      "sourceType": "github",
      "computedHash": "aaa"
    },
    "pr-review": {
      "source": "toss/es-toolkit",
      "sourceType": "github",
      "computedHash": "bbb"
    },
    "issue-label": {
      "source": "toss/es-toolkit",
      "sourceType": "github",
      "computedHash": "ccc"
    },
    "turborepo": {
      "source": "vercel/turborepo",
      "sourceType": "github",
      "computedHash": "ddd"
    },
    "removed-skill": {
      "source": "acme/skills",
      "sourceType": "github",
      "computedHash": "eee"
    }
  }
}
"#,
        )
        .expect("skills-lock.json");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();

        assert!(
            msgs.iter()
                .any(|m| m.contains("Unscoped `toss/es-toolkit` maintainer skill `pr-review`")),
            "expected pr-review maintainer skill finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("Stale `toss/es-toolkit` maintainer skill `issue-label`")),
            "expected stale issue-label lock finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(
                |m| m.contains("Stale Turborepo skill `turborepo` found in `skills-lock.json`")
            ),
            "expected stale turborepo lock finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("Stale skill `removed-skill` in `skills-lock.json`")),
            "expected orphaned skills-lock.json finding, got: {msgs:?}"
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.file.as_deref() == Some(".agents/skills/guide")),
            "consumer es-toolkit skill `guide` must not be flagged, got: {:?}",
            report.findings
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.file.as_deref() == Some(".agents/skills/release")),
            "custom user `release` skill unrelated to es-toolkit must not false-positive, got: {:?}",
            report.findings
        );
        assert_eq!(
            report.findings.len(),
            4,
            "expected exactly 4 findings (pr-review, issue-label, turborepo, removed-skill), got: {:?}",
            report.findings
        );
    }

    #[test]
    fn flags_missing_ts_unsafe_rules_vitest_restore_mocks_rust_unsafe_and_compose_issues() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::write(root.join("AGENTS.md"), "# Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents")).expect("agents dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"a":"mold hook post-edit","b":"mold hook on-stop"}"#,
        )
        .expect("hooks");

        // JS app with missing no-unsafe-* rules & missing restoreMocks
        fs::write(
            root.join("package.json"),
            r##"{"name":"app","type":"module","packageManager":"pnpm@12.30.1","imports":{"#/*":"./src/*"}}"##,
        )
        .expect("pkg");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "minimumReleaseAge: 1440\n",
        )
        .expect("ws");
        fs::write(
            root.join(".oxlintrc.json"),
            r#"{"rules":{"typescript/no-explicit-any":"error"}}"#,
        )
        .expect("oxlint");
        fs::write(root.join("oxfmt.config.ts"), "export default {};\n").expect("oxfmt");
        fs::write(
            root.join("next.config.ts"),
            "export default { reactCompiler: true, cacheComponents: true };\n",
        )
        .expect("next.config");
        fs::write(
            root.join("vitest.config.ts"),
            "export default { test: { environment: 'node' } };\n",
        )
        .expect("vitest");
        fs::create_dir_all(root.join("src")).expect("src");

        // Rust crate relaxing unsafe_code to deny without undocumented_unsafe_blocks or // SAFETY:
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"demo\"\nedition=\"2024\"\n[lints.rust]\nunsafe_code=\"deny\"\n[lints.clippy]\nmod_module_files=\"deny\"\n",
        )
        .expect("cargo");
        fs::write(root.join("rust-toolchain.toml"), "[toolchain]\n").expect("tc");
        fs::write(root.join("deny.toml"), "").expect("deny");
        fs::write(
            root.join("src/lib.rs"),
            "pub fn f() {\n    unsafe { let _ = 1; }\n}\n",
        )
        .expect("lib.rs");

        // Compose with :latest and missing healthcheck + legacy docker-compose.yml
        fs::write(root.join("docker-compose.yml"), "services: {}\n").expect("legacy compose");
        fs::write(
            root.join("compose.yaml"),
            "services:\n  db:\n    image: postgres:latest\n",
        )
        .expect("compose");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();
        assert!(
            msgs.iter()
                .any(|m| m.contains("typescript/no-unsafe-argument")),
            "expected missing no-unsafe-* finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("restoreMocks: true")),
            "expected missing restoreMocks finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("undocumented_unsafe_blocks")),
            "expected missing undocumented_unsafe_blocks finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("// SAFETY:")),
            "expected missing // SAFETY: finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("Legacy `docker-compose.yml`")),
            "expected legacy docker-compose.yml finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("pinned version tag")),
            "expected :latest finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("missing a `healthcheck:`")),
            "expected missing healthcheck finding, got: {msgs:?}"
        );
    }

    #[test]
    fn parses_jsonc_configs_and_catches_workspace_lints_compose_ports_and_deprecated_openapi_ts() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::write(root.join("AGENTS.md"), "# Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents")).expect("agents dir");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"a":"mold hook post-edit","b":"mold hook on-stop"}"#,
        )
        .expect("hooks");

        // JS app with JSONC comments + trailing commas in tsconfig.json & .oxlintrc.json,
        // plus deprecated openapi-typescript in pnpm-workspace.yaml
        fs::write(
            root.join("package.json"),
            r##"{"name":"app","type":"module","packageManager":"pnpm@12.30.1","imports":{"#/*":"./src/*"}}"##,
        )
        .expect("pkg");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "minimumReleaseAge: 1440\ncatalog:\n  openapi-typescript: \"^7.13.0\"\n",
        )
        .expect("ws");
        fs::write(
            root.join("tsconfig.json"),
            r#"{
              // JSONC comment + trailing comma must parse cleanly
              "compilerOptions": {
                "strict": true,
                "noUncheckedIndexedAccess": true,
                "exactOptionalPropertyTypes": true,
                "verbatimModuleSyntax": true,
                "erasableSyntaxOnly": true,
                "noImplicitOverride": true,
                "noImplicitReturns": true,
                "noFallthroughCasesInSwitch": true,
                "noPropertyAccessFromIndexSignature": true,
                "useUnknownInCatchVariables": true,
                "isolatedModules": true,
                "noUncheckedSideEffectImports": true,
                "allowImportingTsExtensions": true,
              },
            }"#,
        )
        .expect("tsconfig");
        fs::write(
            root.join(".oxlintrc.json"),
            r#"{
              /* JSONC block comment */
              "rules": {
                "typescript/no-explicit-any": "error",
                "typescript/no-unsafe-argument": "error",
                "typescript/no-unsafe-assignment": "error",
                "typescript/no-unsafe-call": "error",
                "typescript/no-unsafe-member-access": "error",
                "typescript/no-unsafe-return": "error",
              }
            }"#,
        )
        .expect("oxlint");
        fs::write(root.join("oxfmt.config.ts"), "export default {};\n").expect("oxfmt");
        fs::write(
            root.join("next.config.ts"),
            "export default { reactCompiler: true, cacheComponents: true };\n",
        )
        .expect("next.config");
        fs::create_dir_all(root.join("src")).expect("src");

        // Cargo workspace where member omits `[lints] workspace = true`
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.package]\nedition = \"2024\"\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n[workspace.lints.clippy]\nmod_module_files = \"deny\"\n",
        )
        .expect("root cargo");
        fs::create_dir_all(root.join("crates/rogue/src")).expect("rogue");
        fs::write(
            root.join("crates/rogue/Cargo.toml"),
            "[package]\nname = \"rogue\"\nedition.workspace = true\n",
        )
        .expect("rogue cargo");
        fs::write(root.join("rust-toolchain.toml"), "[toolchain]\n").expect("tc");
        fs::write(root.join("deny.toml"), "").expect("deny");

        // Compose with registry port (no image tag!) and ${TAG:-latest} fallback
        fs::write(
            root.join("compose.yaml"),
            "services:\n  db:\n    image: localhost:5000/my-postgres\n    healthcheck:\n      test: [\"CMD\", \"pg_isready\"]\n  cache:\n    image: valkey/valkey:${VALKEY_TAG:-latest}\n    healthcheck:\n      test: [\"CMD\", \"valkey-cli\", \"ping\"]\n",
        )
        .expect("compose");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();
        assert!(
            !msgs
                .iter()
                .any(|m| m.contains("Missing or invalid tsconfig.json")),
            "JSONC tsconfig.json must parse cleanly, got: {msgs:?}"
        );
        assert!(
            !msgs.iter().any(|m| m.contains("typescript/no-unsafe")),
            "JSONC .oxlintrc.json must parse cleanly, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("maintenance mode") && m.contains("orval")),
            "expected deprecated openapi-typescript finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("does not inherit workspace lints")),
            "expected missing member [lints] workspace = true finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("localhost:5000/my-postgres")),
            "expected untagged registry-port image finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("VALKEY_TAG:-latest")),
            "expected :latest fallback image finding, got: {msgs:?}"
        );
    }

    #[test]
    fn flags_contracts_moon_dockerfile_web_public_js_and_rust_forbid_companion_lints() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();

        fs::write(root.join("AGENTS.md"), "# Rules\n").expect("agents");
        fs::create_dir_all(root.join(".agents/skills/debug-task")).expect("debug-task");
        fs::write(
            root.join(".agents/skills/debug-task/SKILL.md"),
            "---\nname: debug-task\n---\n",
        )
        .expect("debug-task md");
        fs::write(
            root.join(".agents/hooks.json"),
            r#"{"a":"mold hook post-edit","b":"mold hook on-stop"}"#,
        )
        .expect("hooks");

        // Moon workspace + legacy packages/contracts/moon.yml without test-changed exclusion
        fs::create_dir_all(root.join(".moon")).expect("moon");
        fs::write(root.join(".moon/workspace.yml"), "projects:\n  globs: []\n").expect("ws");
        fs::write(
            root.join(".moon/toolchains.yml"),
            "node:\n  version: \"26\"\n",
        )
        .expect("tc");
        fs::create_dir_all(root.join("packages/contracts")).expect("contracts");
        fs::write(
            root.join("packages/contracts/package.json"),
            r#"{"name":"@demo/contracts","devDependencies":{"orval":"catalog:"}}"#,
        )
        .expect("contracts pkg");
        fs::write(
            root.join("packages/contracts/moon.yml"),
            "language: \"typescript\"\ntasks:\n  generate:\n    command: \"orval\"\n",
        )
        .expect("contracts moon");

        // Next.js monorepo app depending on @demo/contracts + plain-JS public/sw.js
        fs::write(
            root.join("package.json"),
            r#"{"name":"demo","type":"module","packageManager":"pnpm@12.30.1"}"#,
        )
        .expect("root pkg");
        fs::write(
            root.join("pnpm-workspace.yaml"),
            "minimumReleaseAge: 1440\n",
        )
        .expect("pnpm ws");
        fs::create_dir_all(root.join("apps/web/src")).expect("web src");
        fs::create_dir_all(root.join("apps/web/public")).expect("web public");
        fs::write(
            root.join("apps/web/public/sw.js"),
            "self.addEventListener('fetch', () => {});\n",
        )
        .expect("sw.js");
        fs::write(
            root.join("apps/web/package.json"),
            r##"{"name":"@demo/web","imports":{"#/*":"./src/*"},"dependencies":{"@demo/contracts":"workspace:*"}}"##,
        )
        .expect("web pkg");
        fs::write(
            root.join(".oxlintrc.json"),
            r#"{
              "rules": {
                "typescript/no-explicit-any": "error",
                "typescript/no-unsafe-argument": "error",
                "typescript/no-unsafe-assignment": "error",
                "typescript/no-unsafe-call": "error",
                "typescript/no-unsafe-member-access": "error",
                "typescript/no-unsafe-return": "error"
              }
            }"#,
        )
        .expect("oxlint");
        fs::write(root.join("oxfmt.config.ts"), "export default {};\n").expect("oxfmt");
        fs::write(
            root.join("apps/web/next.config.ts"),
            "export default { reactCompiler: true, cacheComponents: true };\n",
        )
        .expect("next cfg");
        fs::write(
            root.join("apps/web/tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"noUncheckedIndexedAccess":true,"exactOptionalPropertyTypes":true,"verbatimModuleSyntax":true,"erasableSyntaxOnly":true,"noImplicitOverride":true,"noImplicitReturns":true,"noFallthroughCasesInSwitch":true,"noPropertyAccessFromIndexSignature":true,"useUnknownInCatchVariables":true,"isolatedModules":true,"noUncheckedSideEffectImports":true,"allowImportingTsExtensions":true}}"#,
        )
        .expect("tsconfig");

        // Dockerfile.web missing packages/contracts copies
        fs::write(
            root.join("Dockerfile.web"),
            concat!(
                "FROM node:26-alpine AS builder\n",
                "COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./\n",
                "COPY apps/web/package.json ./apps/web/\n",
                "RUN pnpm install --frozen-lockfile\n",
                "COPY apps/web ./apps/web\n",
            ),
        )
        .expect("Dockerfile.web");

        // Rust v2.2 Cargo.toml with unsafe_code = "forbid" but missing v2.3 companion lints
        fs::write(
            root.join("Cargo.toml"),
            concat!(
                "[package]\nname = \"demo\"\nedition = \"2024\"\n",
                "[lints.rust]\nunsafe_code = \"forbid\"\n",
                "[lints.clippy]\nmod_module_files = \"deny\"\n",
            ),
        )
        .expect("cargo");
        fs::write(root.join("rust-toolchain.toml"), "[toolchain]\n").expect("rust tc");
        fs::write(root.join("deny.toml"), "").expect("deny");

        let report = audit_project(root);
        let msgs: Vec<&str> = report.findings.iter().map(|f| f.message.as_str()).collect();

        assert!(
            msgs.iter()
                .any(|m| m.contains("packages/contracts/moon.yml") && m.contains("mergeDeps")),
            "expected contracts/moon.yml verify-fast finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("packages/contracts/package.json")),
            "expected Dockerfile.web missing contracts/package.json finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("COPY packages/contracts ./packages/contracts")),
            "expected Dockerfile.web missing contracts dir finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|m| m.contains("public/") && m.contains("typescript/no-unsafe-*")),
            "expected public/sw.js oxlint override finding, got: {msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| {
                m.contains("unsafe_op_in_unsafe_fn")
                    && m.contains("undocumented_unsafe_blocks")
                    && m.contains("multiple_unsafe_ops_per_block")
            }),
            "expected Rust defense-in-depth unsafe lints finding alongside unsafe_code = forbid, got: {msgs:?}"
        );

        // Once companion lints are added and Dockerfile uses full context copy, those findings clear
        fs::write(
            root.join("Cargo.toml"),
            concat!(
                "[package]\nname = \"demo\"\nedition = \"2024\"\n",
                "[lints.rust]\nunsafe_code = \"forbid\"\nunsafe_op_in_unsafe_fn = \"deny\"\n",
                "[lints.clippy]\nmod_module_files = \"deny\"\n",
                "undocumented_unsafe_blocks = { level = \"deny\", priority = 0 }\n",
                "multiple_unsafe_ops_per_block = \"deny\"\n",
            ),
        )
        .expect("updated cargo");
        fs::write(
            root.join("Dockerfile.web"),
            "FROM node:26-alpine\nCOPY . .\nRUN pnpm install --frozen-lockfile\n",
        )
        .expect("full copy dockerfile");

        let after = audit_project(root);
        let after_msgs: Vec<&str> = after.findings.iter().map(|f| f.message.as_str()).collect();
        assert!(
            !after_msgs
                .iter()
                .any(|m| m.contains("unsafe_op_in_unsafe_fn")),
            "companion lints finding must clear once configured, got: {after_msgs:?}"
        );
        assert!(
            !after_msgs
                .iter()
                .any(|m| m.contains("Dockerfile copies `apps/web")),
            "COPY . . Dockerfile must not false-positive, got: {after_msgs:?}"
        );
    }
}
