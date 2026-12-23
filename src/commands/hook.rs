//! Native Antigravity lifecycle hook handler (`mold hook post-edit` / `mold hook on-stop`).
//!
//! Runs in <2ms with zero Node.js dependency across Next.js, Rust, Moon, and Terraform repos.

use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::cli::{HookArgs, HookEvent};
use crate::commands::audit::discover_terraform_roots;
use crate::paths::home_dir;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PostToolUsePayload {
    conversation_id: Option<String>,
    artifact_directory_path: Option<String>,
    error: Option<String>,
    tool_call: Option<ToolCallPayload>,
}

#[derive(Debug, Default, Deserialize)]
struct ToolCallPayload {
    args: Option<ToolCallArgs>,
}

#[derive(Debug, Default, Deserialize)]
struct ToolCallArgs {
    #[serde(rename = "Path")]
    path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StopPayload {
    conversation_id: Option<String>,
    artifact_directory_path: Option<String>,
    cwd: Option<String>,
    workspace_paths: Option<Vec<String>>,
    termination_reason: Option<String>,
    continuation_active: Option<bool>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct DirtyState {
    files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StopContinueOutput<'a> {
    decision: &'static str,
    reason: &'a str,
}

const JS_EXTS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "css", "json",
];
const RUST_EXTS: &[&str] = &["rs", "toml"];
const TF_EXTS: &[&str] = &["tf", "tfvars", "hcl"];
const YAML_EXTS: &[&str] = &["yml", "yaml"];

/// Runs `mold hook <post-edit|on-stop>`.
///
/// Hooks always emit valid JSON on stdout and fail open so a transient error never blocks edits.
///
/// # Errors
///
/// Returns `Ok(())` on normal and fail-open paths.
pub fn run(args: &HookArgs) -> Result<()> {
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);

    match args.event {
        HookEvent::PostEdit => {
            let _ = handle_post_edit(&raw);
            print!("{{}}");
        }
        HookEvent::OnStop => match handle_on_stop(&raw) {
            Ok(Some(reason)) => {
                let out = StopContinueOutput {
                    decision: "continue",
                    reason: &reason,
                };
                if let Ok(json) = serde_json::to_string(&out) {
                    print!("{json}");
                } else {
                    print!("{{}}");
                }
            }
            Ok(None) | Err(_) => print!("{{}}"),
        },
    }
    Ok(())
}

fn handle_post_edit(raw: &str) -> Result<()> {
    let payload: PostToolUsePayload = if raw.trim().is_empty() {
        PostToolUsePayload::default()
    } else {
        serde_json::from_str(raw)?
    };

    if payload.error.as_deref().is_some_and(|e| !e.is_empty()) {
        return Ok(());
    }

    let Some(file_path) = payload.tool_call.and_then(|t| t.args).and_then(|a| a.path) else {
        return Ok(());
    };

    if !is_tracked_extension(Path::new(&file_path)) {
        return Ok(());
    }

    let marker = dirty_marker_path(
        payload.conversation_id.as_deref(),
        payload.artifact_directory_path.as_deref(),
    );
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut state: DirtyState = fs::read_to_string(&marker)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    if !state.files.contains(&file_path) {
        state.files.push(file_path);
    }

    fs::write(&marker, format!("{}\n", serde_json::to_string(&state)?))?;
    Ok(())
}

fn handle_on_stop(raw: &str) -> Result<Option<String>> {
    let payload: StopPayload = if raw.trim().is_empty() {
        StopPayload::default()
    } else {
        serde_json::from_str(raw)?
    };

    if payload.termination_reason.as_deref() != Some("NO_TOOL_CALL")
        || payload.continuation_active == Some(true)
    {
        return Ok(None);
    }

    let marker = dirty_marker_path(
        payload.conversation_id.as_deref(),
        payload.artifact_directory_path.as_deref(),
    );

    let Ok(marker_raw) = fs::read_to_string(&marker) else {
        // No code edits recorded during this turn (e.g. Q&A or planning turn) — skip verification.
        return Ok(None);
    };
    let _ = fs::remove_file(&marker);

    let state: DirtyState = serde_json::from_str(&marker_raw).unwrap_or_default();
    let touched: Vec<String> = state
        .files
        .into_iter()
        .filter(|f| Path::new(f).exists())
        .collect();
    if touched.is_empty() {
        return Ok(None);
    }

    let cwd = resolve_workspace_root(&payload);
    let js_files: Vec<&str> = touched
        .iter()
        .map(String::as_str)
        .filter(|f| has_ext(Path::new(f), JS_EXTS))
        .collect();
    let oxfmt_files: Vec<&str> = touched
        .iter()
        .map(String::as_str)
        .filter(|f| has_ext(Path::new(f), JS_EXTS) || has_ext(Path::new(f), YAML_EXTS))
        .collect();
    let rust_files: Vec<&str> = touched
        .iter()
        .map(String::as_str)
        .filter(|f| has_ext(Path::new(f), RUST_EXTS))
        .collect();
    let tf_files: Vec<&str> = touched
        .iter()
        .map(String::as_str)
        .filter(|f| has_ext(Path::new(f), TF_EXTS))
        .collect();

    // 1. Batch safe autofix & formatting once at turn end.
    let bin_dir = cwd.join("node_modules").join(".bin");
    if bin_dir.is_dir() {
        if !js_files.is_empty() {
            let oxlint = bin_dir.join("oxlint");
            if oxlint.is_file() {
                let mut args = vec!["--fix", "--no-error-on-unmatched-pattern"];
                args.extend(js_files.iter().copied());
                let _ = run_silent(&oxlint, &args, &cwd);
            }
        }
        if !oxfmt_files.is_empty() {
            let oxfmt = bin_dir.join("oxfmt");
            if oxfmt.is_file() {
                let mut args = vec!["--no-error-on-unmatched-pattern"];
                args.extend(oxfmt_files.iter().copied());
                let _ = run_silent(&oxfmt, &args, &cwd);
            }
        }
    }

    if !rust_files.is_empty() && cwd.join("Cargo.toml").is_file() {
        let _ = run_silent(Path::new("cargo"), &["fmt", "--all"], &cwd);
    }

    let tf_roots = discover_terraform_roots(&cwd);
    if !tf_files.is_empty() {
        for tf_dir in &tf_roots {
            let _ = run_silent(Path::new("terraform"), &["fmt", "-recursive"], tf_dir);
        }
    }

    // 2. Run the stack-appropriate fast verification gate.
    let moon_bin = if cwd.join(".moon").join("workspace.yml").is_file() {
        resolve_moon_bin(&cwd)
    } else {
        None
    };

    let (gate_label, failure) = if let Some(moon) = moon_bin {
        (
            "moon run :verify-fast --affected",
            run_gate(&moon, &["run", ":verify-fast", "--affected"], &cwd),
        )
    } else if cwd.join("package.json").is_file() && bin_dir.is_dir() {
        (
            "pnpm verify:fast",
            run_gate(Path::new("pnpm"), &["-s", "verify:fast"], &cwd),
        )
    } else if cwd.join("Cargo.toml").is_file() && !rust_files.is_empty() {
        (
            "cargo clippy & unit tests",
            run_gate(Path::new("cargo"), &["fmt", "--all", "--", "--check"], &cwd)
                .or_else(|| {
                    run_gate(
                        Path::new("cargo"),
                        &[
                            "clippy",
                            "--all-targets",
                            "--all-features",
                            "--",
                            "-D",
                            "warnings",
                        ],
                        &cwd,
                    )
                })
                .or_else(|| run_gate(Path::new("cargo"), &["test", "--lib", "--bins"], &cwd)),
        )
    } else if !tf_files.is_empty()
        && let Some(tf_dir) = tf_roots.first()
    {
        (
            "terraform fmt/validate/test",
            run_gate(
                Path::new("terraform"),
                &["fmt", "-check", "-recursive"],
                tf_dir,
            )
            .or_else(|| run_gate(Path::new("terraform"), &["validate"], tf_dir))
            .or_else(|| run_gate(Path::new("terraform"), &["test"], tf_dir)),
        )
    } else {
        ("verify:fast", None)
    };

    Ok(failure.map(|details| {
        format!(
            "{gate_label} failed (note: touched files may have been auto-formatted, so re-read before editing). Fix the issues below before finishing:\n\n{details}"
        )
    }))
}

fn is_tracked_extension(path: &Path) -> bool {
    has_ext(path, JS_EXTS)
        || has_ext(path, RUST_EXTS)
        || has_ext(path, TF_EXTS)
        || has_ext(path, YAML_EXTS)
}

fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|allowed| allowed.eq_ignore_ascii_case(e)))
}

fn dirty_marker_path(conversation_id: Option<&str>, artifact_dir: Option<&str>) -> PathBuf {
    let safe_id: String = conversation_id
        .unwrap_or("default")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let filename = format!(".mold-dirty-{safe_id}.json");
    if let Some(dir) = artifact_dir
        && !dir.is_empty()
    {
        return PathBuf::from(dir).join("scratch").join(filename);
    }
    env::temp_dir().join(filename)
}

fn resolve_workspace_root(payload: &StopPayload) -> PathBuf {
    if let Some(cwd) = payload.cwd.as_deref()
        && !cwd.is_empty()
    {
        return PathBuf::from(cwd);
    }
    if let Some(first) = payload
        .workspace_paths
        .as_ref()
        .and_then(|paths| paths.first())
        && !first.is_empty()
    {
        return PathBuf::from(first);
    }
    env::current_dir()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn resolve_moon_bin(cwd: &Path) -> Option<PathBuf> {
    let local = cwd.join("node_modules").join(".bin").join("moon");
    if local.is_file() {
        return Some(local);
    }
    if let Some(home) = home_dir() {
        let proto = home.join(".proto").join("bin").join("moon");
        if proto.is_file() {
            return Some(proto);
        }
        let moon_home = home.join(".moon").join("bin").join("moon");
        if moon_home.is_file() {
            return Some(moon_home);
        }
    }
    let ok = Command::new("moon")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then(|| PathBuf::from("moon"))
}

fn run_silent(cmd: &Path, args: &[&str], cwd: &Path) -> bool {
    Command::new(cmd)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn run_gate(cmd: &Path, args: &[&str], cwd: &Path) -> Option<String> {
    let output = match Command::new(cmd)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(err) => return Some(format!("failed to execute {}: {err}", cmd.display())),
    };

    if output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}");
    let lines: Vec<&str> = combined.trim().lines().collect();
    let start = lines.len().saturating_sub(30);
    Some(lines[start..].join("\n"))
}
