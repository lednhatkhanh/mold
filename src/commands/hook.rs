//! Native Antigravity lifecycle hook handler (`mold hook post-edit` / `mold hook on-stop`).
//!
//! Runs in <2ms with zero Node.js dependency across Next.js, Rust, Moon, and Terraform repos.

use std::collections::BTreeSet;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::cli::{HookArgs, HookEvent};
use crate::commands::audit::discover_terraform_roots;
use crate::paths::home_dir;

static CONSUME_SEQ: AtomicU64 = AtomicU64::new(0);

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
    name: Option<String>,
    args: Option<ToolCallArgs>,
}

#[derive(Debug, Default, Deserialize)]
struct ToolCallArgs {
    #[serde(rename = "Path", alias = "path")]
    path: Option<String>,
    #[serde(rename = "CommandLine", alias = "command")]
    command_line: Option<String>,
    #[serde(rename = "Cwd", alias = "cwd")]
    cwd: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreToolUsePayload {
    cwd: Option<String>,
    tool_call: Option<ToolCallPayload>,
}

#[derive(Debug, Serialize)]
struct PreToolAskOutput<'a> {
    decision: &'static str,
    reason: &'a str,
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

#[derive(Debug, Default, Deserialize)]
struct LegacyDirtyState {
    files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StopContinueOutput<'a> {
    decision: &'static str,
    reason: &'a str,
}

#[derive(Debug, Default)]
struct TouchedGroups<'a> {
    js_files: Vec<&'a str>,
    oxfmt_files: Vec<&'a str>,
    rust_files: Vec<&'a str>,
    tf_files: Vec<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum VerificationGate {
    Moon { bin: PathBuf },
    PnpmVerifyFast,
    Rust,
    Terraform { root: PathBuf },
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
        HookEvent::PreTool => match handle_pre_tool(&raw) {
            Ok(Some(reason)) => {
                let out = PreToolAskOutput {
                    decision: "ask",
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

fn handle_pre_tool(raw: &str) -> Result<Option<String>> {
    let payload: PreToolUsePayload = if raw.trim().is_empty() {
        return Ok(None);
    } else {
        serde_json::from_str(raw)?
    };
    let Some(tool_call) = payload.tool_call else {
        return Ok(None);
    };
    if tool_call.name.as_deref() != Some("run_command") {
        return Ok(None);
    }
    let Some(args) = tool_call.args else {
        return Ok(None);
    };
    let Some(cmd) = args.command_line else {
        return Ok(None);
    };
    let effective_cwd = resolve_pre_tool_cwd(args.cwd.as_deref(), payload.cwd.as_deref());
    Ok(match_destructive_command(&cmd, effective_cwd.as_deref()).map(str::to_owned))
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn resolve_pre_tool_cwd(args_cwd: Option<&str>, payload_cwd: Option<&str>) -> Option<PathBuf> {
    let p_cwd = non_empty_trimmed(payload_cwd).map(PathBuf::from);
    let a_cwd = non_empty_trimmed(args_cwd).map(PathBuf::from);
    let raw = match (a_cwd, p_cwd) {
        (Some(a), Some(p)) if a.is_relative() => p.join(a),
        (Some(a), _) => a,
        (None, Some(p)) => p,
        (None, None) => return None,
    };
    let abs = if raw.is_absolute() {
        raw
    } else if let Ok(cur) = env::current_dir() {
        cur.join(raw)
    } else {
        raw
    };
    Some(canonicalize_best_effort(&abs))
}

fn has_loom_workflow_config(cwd: Option<&Path>) -> bool {
    let Some(start) = cwd else {
        return false;
    };
    let normalized = canonicalize_best_effort(start);
    let mut cur = normalized.as_path();
    loop {
        if cur.join(".agents/workflow.json").is_file() {
            return true;
        }
        if cur.join(".git").exists() {
            return false;
        }
        let Some(parent) = cur.parent() else {
            return false;
        };
        cur = parent;
    }
}

fn extract_cd_target(cmd_tokens: &[String]) -> Option<&str> {
    let mut idx = 1usize;
    while idx < cmd_tokens.len() {
        let tok = unquote(&cmd_tokens[idx]);
        if tok == "--" {
            return cmd_tokens.get(idx + 1).map(|s| unquote(s));
        }
        if matches!(tok, "-L" | "-P" | "-e" | "-@") {
            idx += 1;
            continue;
        }
        if tok == "-" || tok.starts_with('$') {
            return None;
        }
        return Some(tok);
    }
    None
}

fn extract_git_c_override(cmd_tokens: &[String]) -> Option<PathBuf> {
    let mut override_dir: Option<PathBuf> = None;
    let mut idx = 1usize;
    while idx < cmd_tokens.len() {
        let tok = unquote(&cmd_tokens[idx]);
        if tok == "--" {
            break;
        }
        if tok == "-C" {
            if let Some(val) = cmd_tokens.get(idx + 1).map(|s| unquote(s))
                && !val.is_empty()
            {
                override_dir = Some(match override_dir {
                    Some(prev) => prev.join(val),
                    None => PathBuf::from(val),
                });
            }
            idx += 2;
            continue;
        }
        if let Some(rest) = tok.strip_prefix("-C")
            && !rest.is_empty()
        {
            override_dir = Some(match override_dir {
                Some(prev) => prev.join(rest),
                None => PathBuf::from(rest),
            });
            idx += 1;
            continue;
        }
        if !tok.starts_with('-') {
            break;
        }
        if matches!(
            tok,
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env" | "--super-prefix"
        ) {
            idx += 2;
            continue;
        }
        idx += 1;
    }
    override_dir
}

fn resolve_segment_dir(base_cwd: Option<&Path>, rel_or_abs: &Path) -> PathBuf {
    let joined = if rel_or_abs.is_absolute() {
        rel_or_abs.to_path_buf()
    } else if let Some(base) = base_cwd {
        base.join(rel_or_abs)
    } else if let Ok(cur) = env::current_dir() {
        cur.join(rel_or_abs)
    } else {
        rel_or_abs.to_path_buf()
    };
    canonicalize_best_effort(&joined)
}

fn match_destructive_command(cmd: &str, initial_cwd: Option<&Path>) -> Option<&'static str> {
    match_destructive_command_depth(cmd, 0, initial_cwd)
}

fn match_destructive_command_depth(
    cmd: &str,
    depth: usize,
    initial_cwd: Option<&Path>,
) -> Option<&'static str> {
    if depth > 3 {
        return None;
    }

    // 1. Recursively inspect inner scripts passed to `sh -c "..."`, `bash -c '...'`, `zsh -c "..."`.
    for inner in extract_shell_c_scripts(cmd) {
        if let Some(reason) = match_destructive_command_depth(&inner, depth + 1, initial_cwd) {
            return Some(reason);
        }
    }

    // 2. Split segments cleanly while respecting single/double quotes so `git commit -m "a && terraform destroy"`
    //    stays one segment instead of splitting inside the commit message.
    let mut current_cwd = initial_cwd.map(Path::to_path_buf);
    for segment in split_shell_segments_quote_aware(cmd) {
        let trimmed = segment.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let tokens = tokenize_segment_masking_quotes(trimmed);
        let cmd_tokens = strip_leading_env_and_wrappers(&tokens);
        let Some(first) = cmd_tokens.first().map(String::as_str) else {
            continue;
        };

        if first == "cd" {
            if let Some(target) = extract_cd_target(cmd_tokens) {
                current_cwd = Some(resolve_segment_dir(
                    current_cwd.as_deref(),
                    Path::new(target),
                ));
            }
            continue;
        }

        if matches!(first, "echo" | "printf") {
            continue;
        }
        if first == "git" && cmd_tokens.get(1).map(String::as_str) == Some("commit") {
            continue;
        }

        // Infrastructure destruction
        if (has_token(cmd_tokens, "terraform") || has_token(cmd_tokens, "tofu"))
            && has_token(cmd_tokens, "destroy")
        {
            return Some("Destructive Terraform/OpenTofu destroy requires confirmation.");
        }
        if cmd_tokens
            .iter()
            .any(|t| unquote(t).ends_with("teardown.sh"))
        {
            return Some(
                "Running teardown.sh deletes cloud infrastructure and requires confirmation.",
            );
        }

        // Database destruction
        if has_token(cmd_tokens, "drizzle-kit")
            && (has_token(cmd_tokens, "drop")
                || (has_token(cmd_tokens, "push") && has_token(cmd_tokens, "--force")))
        {
            return Some("Destructive Drizzle schema operation requires confirmation.");
        }
        if has_token(cmd_tokens, "sqlx")
            && ((has_token(cmd_tokens, "migrate") && has_token(cmd_tokens, "revert"))
                || (has_token(cmd_tokens, "database")
                    && (has_token(cmd_tokens, "drop") || has_token(cmd_tokens, "reset"))))
        {
            return Some("Destructive SQLx database/migration operation requires confirmation.");
        }

        // Git history/remote destruction (deferred to Loom when target repo has `.agents/workflow.json`)
        if first == "git" {
            let git_target_cwd = match extract_git_c_override(cmd_tokens) {
                Some(override_dir) => {
                    Some(resolve_segment_dir(current_cwd.as_deref(), &override_dir))
                }
                None => current_cwd.clone(),
            };
            if !has_loom_workflow_config(git_target_cwd.as_deref()) {
                if has_token(cmd_tokens, "push")
                    && (has_token(cmd_tokens, "--force")
                        || has_token(cmd_tokens, "--force-with-lease")
                        || has_token(cmd_tokens, "--force-if-includes")
                        || has_short_flag(cmd_tokens, 'f'))
                {
                    return Some("Force-pushing git history requires confirmation.");
                }
                if has_token(cmd_tokens, "reset") && has_token(cmd_tokens, "--hard") {
                    return Some(
                        "`git reset --hard` discards uncommitted work and requires confirmation.",
                    );
                }
            }
        }

        // Docker Compose / volume data destruction
        if first == "docker" {
            if cmd_tokens
                .windows(2)
                .any(|w| w[0] == "compose" && w[1] == "down")
                && (has_token(cmd_tokens, "--volumes") || has_short_flag(cmd_tokens, 'v'))
            {
                return Some(
                    "`docker compose down -v` deletes named volumes and requires confirmation.",
                );
            }
            if cmd_tokens
                .windows(2)
                .any(|w| w[0] == "volume" && (w[1] == "rm" || w[1] == "prune"))
            {
                return Some(
                    "Deleting Docker volumes removes persistent data and requires confirmation.",
                );
            }
        }
    }
    None
}

fn extract_shell_c_scripts(cmd: &str) -> Vec<String> {
    let mut scripts = Vec::new();
    let chars: Vec<char> = cmd.chars().collect();
    let mut i = 0usize;
    let mut prev_word = String::new();
    let mut cur_word = String::new();
    let mut expect_script = false;

    while i < chars.len() {
        let ch = chars[i];
        if expect_script {
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            if ch == '\'' || ch == '"' {
                let quote = ch;
                i += 1;
                let mut script = String::new();
                while i < chars.len() {
                    if chars[i] == '\\' && quote == '"' && i + 1 < chars.len() {
                        script.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    if chars[i] == quote {
                        i += 1;
                        break;
                    }
                    script.push(chars[i]);
                    i += 1;
                }
                if !script.is_empty() {
                    scripts.push(script);
                }
            }
            expect_script = false;
            prev_word.clear();
            cur_word.clear();
            continue;
        }

        if ch == '\'' || ch == '"' {
            let quote = ch;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && quote == '"' && i + 1 < chars.len() {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '\n' | '(' | ')') {
            if !cur_word.is_empty() {
                let base_prev = prev_word.rsplit('/').next().unwrap_or(&prev_word);
                if matches!(base_prev, "sh" | "bash" | "zsh") && cur_word == "-c" {
                    expect_script = true;
                }
                prev_word = std::mem::take(&mut cur_word);
            }
        } else {
            cur_word.push(ch);
        }
        i += 1;
    }
    scripts
}

fn split_shell_segments_quote_aware(cmd: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in cmd.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            current.push(ch);
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            current.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            current.push(ch);
            continue;
        }
        if matches!(ch, ';' | '|' | '&' | '\n' | '(' | ')') {
            if !current.trim().is_empty() {
                segments.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            continue;
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        segments.push(current);
    }
    segments
}

/// Tokenizes a shell segment while keeping quoted path literals intact (only stripping
/// quote markers on single-token arguments and replacing multi-word quoted literals like
/// commit messages with a placeholder so their inner words never match subcommands).
fn tokenize_segment_masking_quotes(segment: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut quoted_body = String::new();

    for ch in segment.chars() {
        if escaped {
            if quote.is_some() {
                quoted_body.push(ch);
            } else {
                current.push(ch);
            }
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                if !quoted_body.contains(char::is_whitespace) {
                    current.push_str(&quoted_body);
                } else {
                    current.push_str("__QUOTED__");
                }
                quoted_body.clear();
                quote = None;
            } else {
                quoted_body.push(ch);
            }
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn strip_leading_env_and_wrappers(tokens: &[String]) -> &[String] {
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if is_env_assignment(tok) {
            idx += 1;
            continue;
        }
        if matches!(tok, "sudo" | "env" | "command") {
            idx += 1;
            while idx < tokens.len() && tokens[idx].starts_with('-') {
                idx += 1;
            }
            continue;
        }
        break;
    }
    &tokens[idx..]
}

fn is_env_assignment(tok: &str) -> bool {
    let Some((name, _)) = tok.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn has_token(tokens: &[String], needle: &str) -> bool {
    tokens.iter().any(|t| t == needle)
}

fn has_short_flag(tokens: &[String], flag: char) -> bool {
    tokens
        .iter()
        .any(|t| t.starts_with('-') && !t.starts_with("--") && t.len() > 1 && t[1..].contains(flag))
}

fn unquote(tok: &str) -> &str {
    tok.trim_matches('"').trim_matches('\'')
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

    // Atomic POSIX O_APPEND single-line write so parallel PostToolUse hooks never drop paths.
    let mut line = serde_json::to_string(&file_path)?;
    line.push('\n');
    let mut file = OpenOptions::new().create(true).append(true).open(&marker)?;
    file.write_all(line.as_bytes())?;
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
    let legacy_marker = legacy_dirty_marker_path(
        payload.conversation_id.as_deref(),
        payload.artifact_directory_path.as_deref(),
    );

    let recorded = consume_dirty_files(&marker, &legacy_marker);
    if recorded.is_empty() {
        return Ok(None);
    }

    let cwd = resolve_workspace_root(&payload);
    let existing: Vec<String> = recorded
        .iter()
        .filter(|f| resolve_recorded_path(&cwd, f).is_file())
        .cloned()
        .collect();
    let fmt_groups = classify_touched_files(&existing);
    let gate_groups = classify_touched_files(&recorded);

    // 1. Batch safe autofix & formatting once at turn end (only on files that still exist).
    let bin_dir = cwd.join("node_modules").join(".bin");
    if bin_dir.is_dir() {
        if !fmt_groups.js_files.is_empty() {
            let oxlint = bin_dir.join("oxlint");
            if oxlint.is_file() {
                let mut args = vec!["--fix", "--no-error-on-unmatched-pattern"];
                args.extend(fmt_groups.js_files.iter().copied());
                let _ = run_silent(&oxlint, &args, &cwd);
            }
        }
        if !fmt_groups.oxfmt_files.is_empty() {
            let oxfmt = bin_dir.join("oxfmt");
            if oxfmt.is_file() {
                let mut args = vec!["--no-error-on-unmatched-pattern"];
                args.extend(fmt_groups.oxfmt_files.iter().copied());
                let _ = run_silent(&oxfmt, &args, &cwd);
            }
        }
    }

    if !fmt_groups.rust_files.is_empty() && cwd.join("Cargo.toml").is_file() {
        let _ = run_silent(Path::new("cargo"), &["fmt", "--all"], &cwd);
    }

    let tf_roots = discover_terraform_roots(&cwd);
    if !fmt_groups.tf_files.is_empty() {
        for tf_dir in affected_terraform_roots(&cwd, &tf_roots, &fmt_groups.tf_files) {
            let _ = run_silent(Path::new("terraform"), &["fmt", "-recursive"], &tf_dir);
        }
    }

    // 2. Run every applicable fast verification gate independently (including deleted-file turns).
    let moon_bin = if cwd.join(".moon").join("workspace.yml").is_file() {
        resolve_moon_bin(&cwd)
    } else {
        None
    };

    let gates = plan_verification_gates(&cwd, &gate_groups, &tf_roots, moon_bin);
    let mut failures = Vec::new();
    for gate in gates {
        if let Some((label, details)) = execute_gate(&gate, &cwd) {
            failures.push((label, details));
        }
    }

    if failures.is_empty() {
        return Ok(None);
    }

    let summary = if failures.len() == 1 {
        let (label, details) = &failures[0];
        format!(
            "{label} failed (note: touched files may have been auto-formatted, so re-read before editing). Fix the issues below before finishing:\n\n{details}"
        )
    } else {
        let labels: Vec<&str> = failures.iter().map(|(l, _)| l.as_str()).collect();
        let body: Vec<String> = failures
            .iter()
            .map(|(l, d)| format!("### {l}\n{d}"))
            .collect();
        format!(
            "Verification gates failed ({}) (note: touched files may have been auto-formatted, so re-read before editing). Fix the issues below before finishing:\n\n{}",
            labels.join(", "),
            body.join("\n\n")
        )
    };

    Ok(Some(summary))
}

fn consume_dirty_files(marker: &Path, legacy_marker: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();

    // Atomically move the append-only marker aside before reading so concurrent writes aren't lost.
    if let Some(parent) = marker.parent()
        && let Some(stem) = marker.file_name().and_then(|n| n.to_str())
    {
        let seq = CONSUME_SEQ.fetch_add(1, Ordering::Relaxed);
        let consuming = parent.join(format!("{stem}.consuming-{}-{seq}", std::process::id()));
        if fs::rename(marker, &consuming).is_ok() {
            if let Ok(raw) = fs::read_to_string(&consuming) {
                for line in raw.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let parsed = serde_json::from_str::<String>(trimmed)
                        .unwrap_or_else(|_| trimmed.to_owned());
                    if seen.insert(parsed.clone()) {
                        files.push(parsed);
                    }
                }
            }
            let _ = fs::remove_file(&consuming);
        }
    }

    // Drain any legacy `.mold-dirty-<id>.json` left over from earlier versions.
    if let Ok(raw) = fs::read_to_string(legacy_marker) {
        let _ = fs::remove_file(legacy_marker);
        if let Ok(state) = serde_json::from_str::<LegacyDirtyState>(&raw) {
            for f in state.files {
                if seen.insert(f.clone()) {
                    files.push(f);
                }
            }
        }
    }

    files
}

fn classify_touched_files(touched: &[String]) -> TouchedGroups<'_> {
    let mut groups = TouchedGroups::default();
    for file in touched {
        let p = Path::new(file);
        if has_ext(p, JS_EXTS) {
            groups.js_files.push(file.as_str());
            groups.oxfmt_files.push(file.as_str());
        } else if has_ext(p, YAML_EXTS) {
            groups.oxfmt_files.push(file.as_str());
        }
        if has_ext(p, RUST_EXTS) {
            groups.rust_files.push(file.as_str());
        }
        if has_ext(p, TF_EXTS) {
            groups.tf_files.push(file.as_str());
        }
    }
    groups
}

fn plan_verification_gates(
    cwd: &Path,
    groups: &TouchedGroups<'_>,
    tf_roots: &[PathBuf],
    moon_bin: Option<PathBuf>,
) -> Vec<VerificationGate> {
    let mut gates = Vec::new();
    let affected_tf = affected_terraform_roots(cwd, tf_roots, &groups.tf_files);

    if let Some(bin) = moon_bin {
        gates.push(VerificationGate::Moon { bin });
        for tf_root in affected_tf {
            if !tf_root.join("moon.yml").is_file() {
                gates.push(VerificationGate::Terraform { root: tf_root });
            }
        }
        return gates;
    }

    let bin_dir = cwd.join("node_modules").join(".bin");
    if !groups.oxfmt_files.is_empty() && cwd.join("package.json").is_file() && bin_dir.is_dir() {
        gates.push(VerificationGate::PnpmVerifyFast);
    }

    if !groups.rust_files.is_empty() && cwd.join("Cargo.toml").is_file() {
        gates.push(VerificationGate::Rust);
    }

    for tf_root in affected_tf {
        gates.push(VerificationGate::Terraform { root: tf_root });
    }

    gates
}

fn affected_terraform_roots(cwd: &Path, tf_roots: &[PathBuf], tf_files: &[&str]) -> Vec<PathBuf> {
    if tf_files.is_empty() || tf_roots.is_empty() {
        return Vec::new();
    }

    let mut matched = Vec::new();
    for root in tf_roots {
        let canonical_root = canonicalize_best_effort(root);
        let hit = tf_files.iter().any(|f| {
            let p = resolve_recorded_path(cwd, f);
            let canonical_p = canonicalize_best_effort(&p);
            p.starts_with(root) || canonical_p.starts_with(&canonical_root)
        });
        if hit {
            matched.push(root.clone());
        }
    }

    if matched.is_empty() {
        tf_roots.to_vec()
    } else {
        matched
    }
}

fn resolve_recorded_path(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// Canonicalizes `path` even when its leaf file or directory has been deleted by canonicalizing
/// the nearest existing ancestor and re-appending the remaining relative suffix.
fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    for ancestor in path.ancestors().skip(1) {
        if let Ok(canon_anc) = fs::canonicalize(ancestor)
            && let Ok(rel) = path.strip_prefix(ancestor)
        {
            return canon_anc.join(rel);
        }
    }
    path.to_path_buf()
}

fn execute_gate(gate: &VerificationGate, cwd: &Path) -> Option<(String, String)> {
    match gate {
        VerificationGate::Moon { bin } => {
            run_gate(bin, &["run", ":verify-fast", "--affected"], cwd)
                .map(|d| ("moon run :verify-fast --affected".to_owned(), d))
        }
        VerificationGate::PnpmVerifyFast => {
            run_gate(Path::new("pnpm"), &["-s", "verify:fast"], cwd)
                .map(|d| ("pnpm verify:fast".to_owned(), d))
        }
        VerificationGate::Rust => {
            run_gate(Path::new("cargo"), &["fmt", "--all", "--", "--check"], cwd)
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
                        cwd,
                    )
                })
                .or_else(|| run_gate(Path::new("cargo"), &["test", "--lib", "--bins"], cwd))
                .map(|d| ("cargo clippy & unit tests".to_owned(), d))
        }
        VerificationGate::Terraform { root } => {
            let mut err = run_gate(
                Path::new("terraform"),
                &["fmt", "-check", "-recursive"],
                root,
            );
            if err.is_none() && root.join(".terraform").is_dir() {
                err = run_gate(Path::new("terraform"), &["validate"], root)
                    .or_else(|| run_gate(Path::new("terraform"), &["test"], root));
            }
            let rel = root
                .strip_prefix(cwd)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| root.display().to_string());
            let label = if rel.is_empty() || rel == "." {
                "terraform fmt/validate/test".to_owned()
            } else {
                format!("terraform fmt/validate/test ({rel})")
            };
            err.map(|d| (label, d))
        }
    }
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

fn sanitize_conversation_id(conversation_id: Option<&str>) -> String {
    conversation_id
        .unwrap_or("default")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn dirty_marker_path(conversation_id: Option<&str>, artifact_dir: Option<&str>) -> PathBuf {
    let safe_id = sanitize_conversation_id(conversation_id);
    let filename = format!(".mold-dirty-{safe_id}.jsonl");
    if let Some(dir) = artifact_dir
        && !dir.is_empty()
    {
        return PathBuf::from(dir).join("scratch").join(filename);
    }
    env::temp_dir().join(filename)
}

fn legacy_dirty_marker_path(conversation_id: Option<&str>, artifact_dir: Option<&str>) -> PathBuf {
    let safe_id = sanitize_conversation_id(conversation_id);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;
    use tempfile::TempDir;

    #[test]
    fn post_edit_filters_errors_and_untracked_extensions() {
        let tmp = TempDir::new().expect("tempdir");
        let artifact = tmp.path().join("artifacts");
        let ts_file = tmp.path().join("app.ts");
        let md_file = tmp.path().join("README.md");
        fs::write(&ts_file, "export const x = 1;\n").expect("ts");
        fs::write(&md_file, "# Hi\n").expect("md");

        // Error payload -> ignored
        handle_post_edit(
            &serde_json::json!({
                "conversationId": "c1",
                "artifactDirectoryPath": artifact,
                "error": "edit failed",
                "toolCall": { "args": { "Path": ts_file } }
            })
            .to_string(),
        )
        .expect("error payload");

        // Untracked extension -> ignored
        handle_post_edit(
            &serde_json::json!({
                "conversationId": "c1",
                "artifactDirectoryPath": artifact,
                "toolCall": { "args": { "Path": md_file } }
            })
            .to_string(),
        )
        .expect("md payload");

        let marker = dirty_marker_path(Some("c1"), artifact.to_str());
        assert!(!marker.exists(), "marker should not be created");

        // Tracked extension -> recorded
        handle_post_edit(
            &serde_json::json!({
                "conversationId": "c1",
                "artifactDirectoryPath": artifact,
                "toolCall": { "args": { "Path": ts_file } }
            })
            .to_string(),
        )
        .expect("ts payload");

        let legacy = legacy_dirty_marker_path(Some("c1"), artifact.to_str());
        let files = consume_dirty_files(&marker, &legacy);
        assert_eq!(files, vec![ts_file.display().to_string()]);
        assert!(!marker.exists(), "marker should be consumed");
    }

    #[test]
    fn post_edit_parallel_appends_never_drop_paths() {
        let tmp = TempDir::new().expect("tempdir");
        let artifact = Arc::new(tmp.path().join("artifacts"));
        let mut expected = BTreeSet::new();
        let mut handles = Vec::new();

        for i in 0..16 {
            let file_path = tmp.path().join(format!("file-{i}.rs"));
            fs::write(&file_path, "fn main() {}\n").expect("write rs");
            expected.insert(file_path.display().to_string());

            let art = Arc::clone(&artifact);
            handles.push(thread::spawn(move || {
                let payload = serde_json::json!({
                    "conversationId": "parallel-conv",
                    "artifactDirectoryPath": art.as_path(),
                    "toolCall": { "args": { "Path": file_path } }
                })
                .to_string();
                handle_post_edit(&payload).expect("parallel post_edit");
            }));
        }

        for h in handles {
            h.join().expect("thread join");
        }

        let marker = dirty_marker_path(Some("parallel-conv"), artifact.to_str());
        let legacy = legacy_dirty_marker_path(Some("parallel-conv"), artifact.to_str());
        let consumed: BTreeSet<String> =
            consume_dirty_files(&marker, &legacy).into_iter().collect();
        assert_eq!(consumed, expected);
    }

    #[test]
    fn on_stop_skips_non_terminal_or_continuation_turns() {
        let tmp = TempDir::new().expect("tempdir");
        let artifact = tmp.path().join("artifacts");
        let ts_file = tmp.path().join("a.ts");
        fs::write(&ts_file, "export const a = 1;\n").expect("ts");

        handle_post_edit(
            &serde_json::json!({
                "conversationId": "c2",
                "artifactDirectoryPath": artifact,
                "toolCall": { "args": { "Path": ts_file } }
            })
            .to_string(),
        )
        .expect("post_edit");

        let res = handle_on_stop(
            &serde_json::json!({
                "conversationId": "c2",
                "artifactDirectoryPath": artifact,
                "cwd": tmp.path(),
                "terminationReason": "MAX_TURNS",
                "continuationActive": false
            })
            .to_string(),
        )
        .expect("on_stop");
        assert!(res.is_none());

        let res = handle_on_stop(
            &serde_json::json!({
                "conversationId": "c2",
                "artifactDirectoryPath": artifact,
                "cwd": tmp.path(),
                "terminationReason": "NO_TOOL_CALL",
                "continuationActive": true
            })
            .to_string(),
        )
        .expect("on_stop continuation");
        assert!(res.is_none());

        // Marker must still be present because neither call consumed it
        let marker = dirty_marker_path(Some("c2"), artifact.to_str());
        assert!(marker.exists());
    }

    #[test]
    fn plan_verification_gates_selects_independent_stack_gates() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();
        fs::write(root.join("package.json"), "{}\n").expect("pkg");
        fs::create_dir_all(root.join("node_modules/.bin")).expect("bin");
        fs::write(root.join("Cargo.toml"), "[package]\nname=\"x\"\n").expect("cargo");

        let tf_gcp = root.join("infra/gcp");
        let tf_net = root.join("infra/net");
        fs::create_dir_all(&tf_gcp).expect("tf gcp");
        fs::create_dir_all(&tf_net).expect("tf net");
        let tf_roots = vec![tf_gcp.clone(), tf_net.clone()];

        // 1. Terraform-only edit inside a Next.js + TF repo must NOT trigger pnpm verify:fast
        let tf_only_files = vec![tf_gcp.join("main.tf").display().to_string()];
        let groups = classify_touched_files(&tf_only_files);
        let gates = plan_verification_gates(root, &groups, &tf_roots, None);
        assert_eq!(
            gates,
            vec![VerificationGate::Terraform {
                root: tf_gcp.clone()
            }]
        );

        // 2. Mixed Rust + Terraform edit triggers BOTH Rust and the affected Terraform root
        let mixed_files = vec![
            root.join("src/main.rs").display().to_string(),
            tf_net.join("variables.tf").display().to_string(),
        ];
        let groups = classify_touched_files(&mixed_files);
        let gates = plan_verification_gates(root, &groups, &tf_roots, None);
        assert_eq!(
            gates,
            vec![
                VerificationGate::Rust,
                VerificationGate::Terraform {
                    root: tf_net.clone()
                },
            ]
        );

        // 3. Moon workspace delegates to Moon + any Terraform root without moon.yml
        fs::write(tf_gcp.join("moon.yml"), "language: other\n").expect("moon.yml");
        let moon_tf_files = vec![
            tf_gcp.join("main.tf").display().to_string(),
            tf_net.join("main.tf").display().to_string(),
        ];
        let groups = classify_touched_files(&moon_tf_files);
        let moon_bin = PathBuf::from("/usr/local/bin/moon");
        let gates = plan_verification_gates(root, &groups, &tf_roots, Some(moon_bin.clone()));
        assert_eq!(
            gates,
            vec![
                VerificationGate::Moon { bin: moon_bin },
                VerificationGate::Terraform { root: tf_net },
            ]
        );
    }

    #[test]
    fn on_stop_runs_verification_gates_when_recorded_files_were_deleted() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();
        let artifact = root.join("artifacts");

        // Create a tiny broken Rust crate (missing deleted submodule `src/helper.rs`)
        fs::create_dir_all(root.join("src")).expect("src dir");
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"deleted-turn-test\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .expect("Cargo.toml");
        fs::write(root.join("src/lib.rs"), "pub mod helper;\n").expect("lib.rs");
        let helper_rs = root.join("src/helper.rs");
        fs::write(&helper_rs, "pub fn ok() {}\n").expect("helper.rs");

        // Record `src/helper.rs`, then delete it before `on-stop` executes
        handle_post_edit(
            &serde_json::json!({
                "conversationId": "deleted-turn",
                "artifactDirectoryPath": artifact,
                "toolCall": { "args": { "Path": helper_rs } }
            })
            .to_string(),
        )
        .expect("post_edit");
        fs::remove_file(&helper_rs).expect("delete helper.rs");
        assert!(!helper_rs.exists());

        // Also check deleted `.tf` path resolution against canonicalized Terraform root
        let tf_gcp = root.join("infra/gcp");
        fs::create_dir_all(&tf_gcp).expect("tf_gcp");
        let deleted_tf = tf_gcp.join("removed.tf").display().to_string();
        let affected =
            affected_terraform_roots(root, std::slice::from_ref(&tf_gcp), &[deleted_tf.as_str()]);
        assert_eq!(affected, vec![tf_gcp]);

        // `on-stop` must NOT return early — it must run the Rust gate and catch the broken `mod helper;`
        let res = handle_on_stop(
            &serde_json::json!({
                "conversationId": "deleted-turn",
                "artifactDirectoryPath": artifact,
                "cwd": root,
                "terminationReason": "NO_TOOL_CALL",
                "continuationActive": false
            })
            .to_string(),
        )
        .expect("on_stop");
        let reason = res.expect("deleted-file turn must run verification gate and report failure");
        assert!(
            reason.contains("cargo clippy & unit tests failed"),
            "unexpected failure summary: {reason}"
        );
    }

    #[test]
    fn pre_tool_flags_destructive_commands_and_allows_safe_ones() {
        for destructive in [
            "terraform destroy",
            "cd infra/gcp && ./scripts/teardown.sh",
            "sh \"./infra/gcp/scripts/teardown.sh\"",
            "sh -c 'terraform destroy -auto-approve'",
            "bash -c \"git reset --hard HEAD~1\"",
            "pnpm exec drizzle-kit drop",
            "pnpm exec drizzle-kit push --force",
            "sqlx migrate revert",
            "sqlx database drop -y",
            "git push --force origin main",
            "git push -f",
            "git push -uf origin main",
            "git push --force-if-includes origin main",
            "GIT_SSH_COMMAND=ssh git push -f origin main",
            "(cd repo && git reset --hard HEAD~1)",
            "docker compose down -v",
            "docker compose down -vf",
            "COMPOSE_PROFILES=dev docker compose down --volumes",
            "sudo docker volume rm pgdata",
            "docker volume prune -f",
        ] {
            let reason = handle_pre_tool(
                &serde_json::json!({
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": destructive }
                    }
                })
                .to_string(),
            )
            .expect("pre_tool parse");
            assert!(
                reason.is_some(),
                "expected destructive command to trigger ask: {destructive}"
            );
        }

        for safe in [
            "cargo test --lib",
            "git status",
            "git push origin feat/v2.3",
            "git commit -m \"feat: mention terraform destroy in docs\"",
            "git commit -m \"docs: explain a && terraform destroy and git push -f\"",
            "echo \"foo; docker compose down -v\"",
            "docker compose down",
            "terraform plan",
            "pnpm exec drizzle-kit generate",
        ] {
            let reason = handle_pre_tool(
                &serde_json::json!({
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": safe }
                    }
                })
                .to_string(),
            )
            .expect("pre_tool parse");
            assert!(
                reason.is_none(),
                "expected safe command to pass silently: {safe}, got {reason:?}"
            );
        }
    }

    #[test]
    fn pre_tool_defers_git_to_loom_when_workflow_json_exists_but_keeps_infra_db_docker_guards() {
        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path();
        fs::create_dir_all(root.join(".git")).expect(".git");
        fs::create_dir_all(root.join(".agents")).expect(".agents");
        fs::create_dir_all(root.join("apps/web")).expect("subdir");
        fs::write(
            root.join(".agents/workflow.json"),
            r#"{"schema_version":1,"branch_policy":"pr-only"}"#,
        )
        .expect("workflow.json");

        // Git commands defer cleanly to Loom from repo root or nested subdirs
        for git_cmd in ["git push --force origin main", "git reset --hard HEAD~1"] {
            let reason = handle_pre_tool(
                &serde_json::json!({
                    "cwd": root.join("apps/web"),
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": git_cmd }
                    }
                })
                .to_string(),
            )
            .expect("pre_tool parse");
            assert!(
                reason.is_none(),
                "expected git command to defer to Loom when .agents/workflow.json exists: {git_cmd}"
            );
        }

        // Infra, DB, and Docker destruction checks remain active under Mold
        for mold_cmd in [
            "terraform destroy",
            "pnpm exec drizzle-kit drop",
            "sqlx database drop -y",
            "docker compose down -v",
        ] {
            let reason = handle_pre_tool(
                &serde_json::json!({
                    "cwd": root,
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": mold_cmd }
                    }
                })
                .to_string(),
            )
            .expect("pre_tool parse");
            assert!(
                reason.is_some(),
                "expected Mold infra/DB/Docker guard to stay active alongside Loom: {mold_cmd}"
            );
        }

        // Empty args.Cwd must NOT shadow valid payload.cwd
        let empty_args_cwd = handle_pre_tool(
            &serde_json::json!({
                "cwd": root,
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": "git push --force origin main", "Cwd": "   " }
                }
            })
            .to_string(),
        )
        .expect("pre_tool parse");
        assert!(
            empty_args_cwd.is_none(),
            "blank args.Cwd should fall back to payload.cwd"
        );

        // Relative args.Cwd resolves against payload.cwd
        let rel_args_cwd = handle_pre_tool(
            &serde_json::json!({
                "cwd": root,
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": "git reset --hard HEAD~1", "Cwd": "apps/web" }
                }
            })
            .to_string(),
        )
        .expect("pre_tool parse");
        assert!(
            rel_args_cwd.is_none(),
            "relative args.Cwd inside Loom repo should defer git to Loom"
        );

        // Nested child .git repo without .agents/workflow.json must NOT defer to parent's workflow.json
        let nested_plain = root.join("nested-plain");
        fs::create_dir_all(nested_plain.join(".git")).expect("nested .git");
        let nested_res = handle_pre_tool(
            &serde_json::json!({
                "cwd": root,
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": "git push --force origin main", "cwd": nested_plain }
                }
            })
            .to_string(),
        )
        .expect("pre_tool parse");
        assert!(
            nested_res.is_some(),
            "nested .git repo without workflow.json must NOT defer git guards to parent"
        );

        // Cross-repo `cd` and `git -C` targeting a non-Loom repo from a Loom repo must stay guarded
        let sibling_plain = tmp.path().join("sibling-mold");
        fs::create_dir_all(sibling_plain.join(".git")).expect("sibling .git");
        for cross_cmd in [
            format!(
                "cd {} && git push --force origin main",
                sibling_plain.display()
            ),
            format!(
                "git -C {} push --force origin main",
                sibling_plain.display()
            ),
        ] {
            let res = handle_pre_tool(
                &serde_json::json!({
                    "cwd": root,
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": cross_cmd }
                    }
                })
                .to_string(),
            )
            .expect("pre_tool parse");
            assert!(
                res.is_some(),
                "cross-repo command into non-Loom repo must stay guarded by Mold: {cross_cmd}"
            );
        }

        // Cross-repo `cd` into a Loom repo from a non-Loom repo defers to Loom (no duplicate ask)
        let res_into_loom = handle_pre_tool(
            &serde_json::json!({
                "cwd": sibling_plain,
                "toolCall": {
                    "name": "run_command",
                    "args": { "CommandLine": format!("cd {} && git push --force origin main", root.display()) }
                }
            })
            .to_string(),
        )
        .expect("pre_tool parse");
        assert!(
            res_into_loom.is_none(),
            "cross-repo cd into Loom repo should defer git to Loom"
        );
    }

    #[test]
    fn hooks_accept_lowercase_path_and_command_aliases() {
        let tmp = TempDir::new().expect("tempdir");
        let artifact = tmp.path().join("artifacts");
        let rs_file = tmp.path().join("lib.rs");
        fs::write(&rs_file, "pub fn ok() {}\n").expect("write rs");

        handle_post_edit(
            &serde_json::json!({
                "conversationId": "alias-conv",
                "artifactDirectoryPath": artifact,
                "toolCall": { "name": "edit_file", "args": { "path": rs_file } }
            })
            .to_string(),
        )
        .expect("lowercase path post_edit");

        let marker = dirty_marker_path(Some("alias-conv"), artifact.to_str());
        let legacy = legacy_dirty_marker_path(Some("alias-conv"), artifact.to_str());
        assert_eq!(
            consume_dirty_files(&marker, &legacy),
            vec![rs_file.display().to_string()]
        );

        let res = handle_pre_tool(
            &serde_json::json!({
                "cwd": tmp.path(),
                "toolCall": {
                    "name": "run_command",
                    "args": { "command": "terraform destroy -auto-approve" }
                }
            })
            .to_string(),
        )
        .expect("lowercase command pre_tool");
        assert!(res.is_some(), "lowercase command alias must still guard");
    }
}
