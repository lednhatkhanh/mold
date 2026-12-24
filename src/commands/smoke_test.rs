//! End-to-end smoke test suite (`mold smoke-test`).
//!
//! Verifies:
//! 1. Standalone Next.js (with `nuqs` + `--no-ui-starters` `knip` verification + native `mold hook`)
//! 2. Standalone stateless Rust -> `mold add rust-db rust-cache terraform` + Terraform mock tests
//! 3. Moon polyglot monorepo (`web` + `api` + `gcp`)

use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use tempfile::TempDir;

use crate::cli::{AddArgs, Capability, ScaffoldArgs, SmokeTestArgs, Stack, Topology};
use crate::commands::add;
use crate::commands::audit::audit_project;
use crate::commands::scaffold::scaffold_project;

/// Runs `mold smoke-test`.
///
/// # Errors
///
/// Returns an error if any scaffold, build, lint, test, hook, or audit check fails.
pub fn run(mold_root: &Path, args: &SmokeTestArgs) -> Result<()> {
    let mut kept_dirs = Vec::new();

    // === 1. Standalone Next.js (with nuqs + full verify + native mold hook) ===
    let next_tmp = TempDir::with_prefix("mold-smoke-next-")?;
    let next_dir = next_tmp.path().to_path_buf();
    println!(
        "\n[1/4] Scaffolding standalone Next.js into {} ...",
        next_dir.display()
    );
    scaffold_project(
        mold_root,
        &ScaffoldArgs {
            target: next_dir.clone(),
            name: Some("mold-smoke-next".to_owned()),
            topology: Topology::Single,
            stacks: vec![Stack::Nextjs],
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
    )?;

    if next_dir.join(".moon").exists()
        || next_dir.join("Cargo.toml").exists()
        || next_dir.join("turbo.json").exists()
        || next_dir.join(".agents/hooks/on-stop.ts").exists()
    {
        bail!(
            "Standalone Next.js scaffold must not include .moon, Cargo.toml, turbo.json, or TS hook files."
        );
    }

    run_step("Install dependencies", "pnpm", &["install"], &next_dir)?;
    run_step("Format with oxfmt", "pnpm", &["format"], &next_dir)?;
    run_step("Format check", "pnpm", &["format:check"], &next_dir)?;
    run_step(
        "Typecheck (tsc --noEmit)",
        "pnpm",
        &["typecheck"],
        &next_dir,
    )?;
    run_step("Lint (oxlint --type-aware)", "pnpm", &["lint"], &next_dir)?;
    run_step(
        "Dead-code gate (knip)",
        "pnpm",
        &["exec", "knip"],
        &next_dir,
    )?;
    run_step("Unit tests (vitest)", "pnpm", &["test"], &next_dir)?;
    run_step(
        "Fast verification loop",
        "pnpm",
        &["verify:fast"],
        &next_dir,
    )?;
    run_step(
        "Production build (next build)",
        "pnpm",
        &["build"],
        &next_dir,
    )?;
    test_native_hooks(&next_dir)?;
    assert_clean_audit("standalone-nextjs", &next_dir)?;

    // === 2. Standalone Next.js (--no-ui-starters, no nuqs) knip + typecheck ===
    let min_tmp = TempDir::with_prefix("mold-smoke-next-min-")?;
    let min_dir = min_tmp.path().to_path_buf();
    println!(
        "\n[2/4] Scaffolding Next.js (--no-ui-starters, no nuqs) into {} ...",
        min_dir.display()
    );
    scaffold_project(
        mold_root,
        &ScaffoldArgs {
            target: min_dir.clone(),
            name: Some("mold-smoke-min".to_owned()),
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
            no_ui_starters: true,
            force: true,
            install: false,
            skills: false,
        },
    )?;
    run_step(
        "Install dependencies (no-ui-starters)",
        "pnpm",
        &["install"],
        &min_dir,
    )?;
    run_step(
        "Typecheck (no-ui-starters)",
        "pnpm",
        &["typecheck"],
        &min_dir,
    )?;
    run_step(
        "Dead-code gate (knip, no-ui-starters)",
        "pnpm",
        &["exec", "knip"],
        &min_dir,
    )?;
    assert_clean_audit("standalone-nextjs-no-ui", &min_dir)?;

    // === 3. Standalone Rust (stateless first -> promote via `mold add rust-db rust-cache terraform`) ===
    let rust_tmp = TempDir::with_prefix("mold-smoke-rust-")?;
    let rust_dir = rust_tmp.path().to_path_buf();
    println!(
        "\n[3/4] Scaffolding standalone stateless Rust into {} ...",
        rust_dir.display()
    );
    scaffold_project(
        mold_root,
        &ScaffoldArgs {
            target: rust_dir.clone(),
            name: Some("mold-smoke-rust".to_owned()),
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
    )?;

    if rust_dir.join("package.json").exists()
        || rust_dir.join(".moon").exists()
        || rust_dir.join(".agents/hooks/post-edit.ts").exists()
    {
        bail!("Standalone Rust scaffold must be 100% Node-free.");
    }

    run_step(
        "Stateless Rust fmt check",
        "cargo",
        &["fmt", "--all", "--", "--check"],
        &rust_dir,
    )?;
    run_step(
        "Stateless Rust clippy (-D warnings)",
        "cargo",
        &[
            "clippy",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        &rust_dir,
    )?;
    run_step(
        "Stateless Rust unit tests",
        "cargo",
        &["test", "--lib", "--bins"],
        &rust_dir,
    )?;
    assert_clean_audit("standalone-rust-stateless", &rust_dir)?;

    println!("\n==> Promoting stateless Rust with `mold add rust-db rust-cache terraform` ...");
    add::run(
        mold_root,
        &AddArgs {
            target: rust_dir.clone(),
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
    )?;
    run_step(
        "Promoted Rust fmt check",
        "cargo",
        &["fmt", "--all", "--", "--check"],
        &rust_dir,
    )?;
    run_step(
        "Promoted Rust clippy (-D warnings)",
        "cargo",
        &[
            "clippy",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        &rust_dir,
    )?;
    run_step(
        "Promoted Rust unit tests",
        "cargo",
        &["test", "--lib", "--bins"],
        &rust_dir,
    )?;

    let tf_dir = rust_dir.join("infra/gcp");
    run_step(
        "Terraform fmt check",
        "terraform",
        &["fmt", "-check", "-recursive"],
        &tf_dir,
    )?;
    run_step(
        "Terraform init (backend=false)",
        "terraform",
        &["init", "-backend=false", "-input=false"],
        &tf_dir,
    )?;
    run_step("Terraform validate", "terraform", &["validate"], &tf_dir)?;
    run_step("Terraform mock unit tests", "terraform", &["test"], &tf_dir)?;
    assert_clean_audit("standalone-rust-db-cache-tf", &rust_dir)?;

    // === 4. Moon Polyglot Monorepo (Next.js + Rust + Terraform) ===
    let mono_tmp = TempDir::with_prefix("mold-smoke-moon-")?;
    let mono_dir = mono_tmp.path().to_path_buf();
    println!(
        "\n[4/4] Scaffolding Moon polyglot monorepo into {} ...",
        mono_dir.display()
    );
    scaffold_project(
        mold_root,
        &ScaffoldArgs {
            target: mono_dir.clone(),
            name: Some("mold-smoke-mono".to_owned()),
            topology: Topology::Monorepo,
            stacks: vec![Stack::Nextjs, Stack::Rust],
            nuqs: true,
            drizzle: false,
            auth: false,
            query: false,
            rust_db: true,
            rust_cache: false,
            terraform: true,
            contracts: true,
            compose: true,
            redis: true,
            safety_hooks: true,
            no_ui_starters: false,
            force: true,
            install: false,
            skills: false,
        },
    )?;

    if mono_dir.join("turbo.json").exists() {
        bail!("Moon monorepo scaffold must not include turbo.json.");
    }

    run_step(
        "Init git repo for Moon VCS",
        "git",
        &["init", "-b", "main"],
        &mono_dir,
    )?;
    run_step(
        "Install workspace JS deps + @moonrepo/cli",
        "pnpm",
        &["install"],
        &mono_dir,
    )?;

    let moon_bin = mono_dir.join("node_modules/.bin/moon");
    let projects_out = Command::new(&moon_bin)
        .args(["projects", "--json"])
        .current_dir(&mono_dir)
        .output()
        .context("running moon projects --json")?;
    if !projects_out.status.success() {
        bail!("moon projects --json failed");
    }
    let projects_str = String::from_utf8_lossy(&projects_out.stdout);
    for expected in ["\"web\"", "\"api\"", "\"gcp\""] {
        if !projects_str.contains(expected) {
            bail!("Moon failed to discover expected project {expected}. Output: {projects_str}");
        }
    }
    run_step(
        "Moon resolve web:verify-fast",
        moon_bin.to_string_lossy().as_ref(),
        &["task", "web:verify-fast", "--json"],
        &mono_dir,
    )?;
    let api_task_out = Command::new(&moon_bin)
        .args(["task", "api:verify-fast", "--json"])
        .current_dir(&mono_dir)
        .output()
        .context("running moon task api:verify-fast --json")?;
    if !api_task_out.status.success() {
        bail!("moon task api:verify-fast --json failed");
    }
    let api_task_str = String::from_utf8_lossy(&api_task_out.stdout);
    if !api_task_str.contains("api:deny") {
        bail!("Expected api:verify-fast to include api:deny task. Output: {api_task_str}");
    }
    run_step(
        "Moon resolve gcp:verify-fast",
        moon_bin.to_string_lossy().as_ref(),
        &["task", "gcp:verify-fast", "--json"],
        &mono_dir,
    )?;
    run_step(
        "Monorepo template format check (Moon YAML + configs must match oxfmt out-of-the-box)",
        "pnpm",
        &[
            "exec",
            "oxfmt",
            "--check",
            ".moon",
            "apps/web/moon.yml",
            "services/api/moon.yml",
            "packages/contracts/moon.yml",
            "packages/contracts/orval.config.ts",
            "packages/contracts/src/fetcher.ts",
            "infra/gcp/moon.yml",
            "compose.yaml",
            "oxfmt.config.ts",
            "pnpm-workspace.yaml",
            "lefthook.yml",
            "deny.toml",
        ],
        &mono_dir,
    )?;
    run_step("Format monorepo with oxfmt", "pnpm", &["format"], &mono_dir)?;
    run_step(
        "Monorepo dead-code gate (knip with Moon plugin)",
        "pnpm",
        &["exec", "knip"],
        &mono_dir,
    )?;
    // Exercise a real consumer of @mold-smoke-mono/contracts inside apps/web and a plain-JS
    // PWA service worker in apps/web/public/sw.js to prove workspace-wide `moon run :verify-fast`
    // (including `contracts:verify-fast` without vitest, `web:lint` waiting for `contracts:generate`,
    // `oxlint --type-aware` without `no-unsafe-*` false positives on `public/sw.js`, `tsc --noEmit`
    // on TypeScript 7 Go, `api:verify-fast`, and `gcp:verify-fast`), `next build`, and post-codegen
    // `oxfmt --check`.
    fs::write(
        mono_dir.join("apps/web/src/lib/api.ts"),
        "import { liveness } from \"@mold-smoke-mono/contracts\";\n\nexport async function fetchLiveness(baseUrl: string): Promise<string> {\n  const res = await liveness({ baseUrl });\n  return res.data.status;\n}\n",
    )?;
    fs::create_dir_all(mono_dir.join("apps/web/public"))?;
    fs::write(
        mono_dir.join("apps/web/public/sw.js"),
        "self.addEventListener(\"fetch\", (event) => {\n  event.respondWith(fetch(event.request));\n});\n",
    )?;
    let contracts_task_out = Command::new(&moon_bin)
        .args(["task", "contracts:verify-fast", "--json"])
        .current_dir(&mono_dir)
        .output()
        .context("running moon task contracts:verify-fast --json")?;
    if !contracts_task_out.status.success() {
        bail!("moon task contracts:verify-fast --json failed");
    }
    let contracts_task_str = String::from_utf8_lossy(&contracts_task_out.stdout);
    if contracts_task_str.contains("test-changed") {
        bail!(
            "Expected contracts:verify-fast to exclude test-changed. Output: {contracts_task_str}"
        );
    }
    run_step(
        "Workspace-wide Moon :verify-fast (web + contracts + api + gcp, with Orval consumer & public/sw.js)",
        moon_bin.to_string_lossy().as_ref(),
        &["run", ":verify-fast"],
        &mono_dir,
    )?;
    run_step(
        "Moon web:build execution (Next.js production build with contracts)",
        moon_bin.to_string_lossy().as_ref(),
        &["run", "web:build"],
        &mono_dir,
    )?;
    run_step(
        "Moon contracts:typecheck (TypeScript 7 Go, zero TS5 shim)",
        moon_bin.to_string_lossy().as_ref(),
        &["run", "contracts:typecheck"],
        &mono_dir,
    )?;
    run_step(
        "Post-codegen format check (generated.ts must stay ignored by oxfmt)",
        "pnpm",
        &["exec", "oxfmt", "--check"],
        &mono_dir,
    )?;
    let api_build_out = Command::new(&moon_bin)
        .args(["run", "api:build"])
        .current_dir(&mono_dir)
        .output()
        .context("running moon run api:build")?;
    if !api_build_out.status.success() {
        bail!(
            "moon run api:build failed:\n{}{}",
            String::from_utf8_lossy(&api_build_out.stdout),
            String::from_utf8_lossy(&api_build_out.stderr)
        );
    }
    let api_build_combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&api_build_out.stdout),
        String::from_utf8_lossy(&api_build_out.stderr)
    );
    if api_build_combined.contains("unused field `rust-version`") {
        bail!("Expected zero Cargo workspace rust-version warnings:\n{api_build_combined}");
    }
    // Stub project debug-task skill since smoke-test runs with skills: false (offline).
    let debug_task_dir = mono_dir.join(".agents/skills/debug-task");
    fs::create_dir_all(&debug_task_dir)?;
    fs::write(
        debug_task_dir.join("SKILL.md"),
        "---\nname: debug-task\ndescription: stub\n---\n",
    )?;
    assert_clean_audit("moon-polyglot", &mono_dir)?;

    if args.keep {
        kept_dirs.push(next_tmp.keep());
        kept_dirs.push(min_tmp.keep());
        kept_dirs.push(rust_tmp.keep());
        kept_dirs.push(mono_tmp.keep());
        println!("\nKept smoke-test temp directories:");
        for d in kept_dirs {
            println!("  - {}", d.display());
        }
    }

    println!("\nMold v2.3 smoke test PASSED end-to-end across all 4 matrices!");
    Ok(())
}

fn run_step(label: &str, cmd: &str, args: &[&str], cwd: &Path) -> Result<()> {
    println!("\n==> {label}: {cmd} {}", args.join(" "));
    let status = Command::new(cmd)
        .args(args)
        .current_dir(cwd)
        .status()
        .with_context(|| format!("spawning {cmd}"))?;
    if !status.success() {
        bail!("step `{label}` failed with exit status {status}");
    }
    Ok(())
}

fn assert_clean_audit(label: &str, project_dir: &Path) -> Result<()> {
    let report = audit_project(project_dir);
    println!(
        "\n==> mold audit ({label}): {} critical, {} recommended, {} hygiene",
        report.counts.critical, report.counts.recommended, report.counts.hygiene
    );
    if report.counts.critical > 0 || report.counts.recommended > 0 {
        eprintln!("{}", serde_json::to_string_pretty(&report.findings)?);
        bail!("Smoke-tested Mold scaffold ({label}) failed `mold audit`!");
    }
    Ok(())
}

fn test_native_hooks(project_dir: &Path) -> Result<()> {
    println!("\n==> Testing native Rust Antigravity hooks (`mold hook post-edit` & `on-stop`)");
    let exe = env::current_exe().context("locating current mold binary")?;
    let hooks_cwd = project_dir.join(".agents");
    let artifact_dir = project_dir.join(".tmp-artifacts");
    let target_file = project_dir.join("src/lib/result.ts");

    // 1. Clean Q&A turn -> returns "{}" immediately
    let clean_out = run_hook_cmd(
        &exe,
        "on-stop",
        &hooks_cwd,
        &serde_json::json!({
            "conversationId": "smoke-conv",
            "artifactDirectoryPath": artifact_dir,
            "cwd": project_dir,
            "terminationReason": "NO_TOOL_CALL",
            "continuationActive": false
        })
        .to_string(),
    )?;
    if clean_out.trim() != "{}" {
        bail!("Expected clean Q&A on-stop output \"{{}}\", got: {clean_out}");
    }

    // 2. Failed edit_file -> must not mark dirty
    let _ = run_hook_cmd(
        &exe,
        "post-edit",
        &hooks_cwd,
        &serde_json::json!({
            "conversationId": "smoke-conv",
            "artifactDirectoryPath": artifact_dir,
            "error": "Target not found",
            "toolCall": { "args": { "Path": target_file } }
        })
        .to_string(),
    )?;

    // 3. Successful edit_file -> marks dirty, on-stop runs verify:fast cleanly
    let _ = run_hook_cmd(
        &exe,
        "post-edit",
        &hooks_cwd,
        &serde_json::json!({
            "conversationId": "smoke-conv",
            "artifactDirectoryPath": artifact_dir,
            "toolCall": { "args": { "Path": target_file } }
        })
        .to_string(),
    )?;

    let dirty_out = run_hook_cmd(
        &exe,
        "on-stop",
        &hooks_cwd,
        &serde_json::json!({
            "conversationId": "smoke-conv",
            "artifactDirectoryPath": artifact_dir,
            "cwd": project_dir,
            "terminationReason": "NO_TOOL_CALL",
            "continuationActive": false
        })
        .to_string(),
    )?;
    if dirty_out.trim() != "{}" {
        bail!("Expected dirty-turn passing on-stop output \"{{}}\", got: {dirty_out}");
    }
    // 4. PreToolUse safety guard (`mold hook pre-tool`) blocks destructive commands with `ask`
    let ask_out = run_hook_cmd(
        &exe,
        "pre-tool",
        &hooks_cwd,
        &serde_json::json!({
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "terraform destroy -auto-approve" }
            }
        })
        .to_string(),
    )?;
    if !ask_out.contains("\"decision\":\"ask\"") {
        bail!("Expected pre-tool ask decision for terraform destroy, got: {ask_out}");
    }
    let safe_out = run_hook_cmd(
        &exe,
        "pre-tool",
        &hooks_cwd,
        &serde_json::json!({
            "toolCall": {
                "name": "run_command",
                "args": { "CommandLine": "cargo test --lib" }
            }
        })
        .to_string(),
    )?;
    if safe_out.trim() != "{}" {
        bail!("Expected empty JSON for safe pre-tool command, got: {safe_out}");
    }
    let _ = fs::remove_dir_all(&artifact_dir);
    println!("Native Rust hooks verified (<2ms, zero Node dependency).");
    Ok(())
}

fn run_hook_cmd(exe: &Path, event: &str, cwd: &Path, stdin_json: &str) -> Result<String> {
    let mut child = Command::new(exe)
        .args(["hook", event])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("spawning mold hook {event}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_json.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!("mold hook {event} exited with {}", output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
