//! Canonical resolution of the Mold plugin root directory.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Resolves the Mold plugin root directory (containing `plugin.json` and `skills/`).
///
/// Resolution order:
/// 1. Explicit `--mold-root` CLI override
/// 2. `MOLD_ROOT` environment variable (set by `bin/mold`)
/// 3. Ancestors of the current executable (`target/release/mold` -> plugin root)
/// 4. `~/.gemini/config/plugins/mold` symlink/directory
/// 5. Current working directory
///
/// # Errors
///
/// Returns an error if no valid Mold plugin root containing `plugin.json` can be found.
pub fn resolve_mold_root(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return validate_root(path)
            .with_context(|| format!("invalid --mold-root {}", path.display()));
    }

    if let Ok(env_root) = env::var("MOLD_ROOT")
        && !env_root.trim().is_empty()
    {
        let p = PathBuf::from(env_root);
        if let Ok(valid) = validate_root(&p) {
            return Ok(valid);
        }
    }

    if let Ok(exe) = env::current_exe() {
        let canonical_exe = fs::canonicalize(&exe).unwrap_or(exe);
        for ancestor in canonical_exe.ancestors().skip(1) {
            if is_mold_root(ancestor) {
                return Ok(ancestor.to_path_buf());
            }
        }
    }

    if let Some(home) = home_dir() {
        let linked = home
            .join(".gemini")
            .join("config")
            .join("plugins")
            .join("mold");
        if let Ok(valid) = validate_root(&linked) {
            return Ok(valid);
        }
    }

    if let Ok(cwd) = env::current_dir()
        && let Ok(valid) = validate_root(&cwd)
    {
        return Ok(valid);
    }

    bail!(
        "could not locate Mold plugin root (plugin.json + skills/); pass --mold-root or set MOLD_ROOT"
    )
}

/// Returns the user's home directory from `HOME` or `USERPROFILE`.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn is_mold_root(path: &Path) -> bool {
    path.join("plugin.json").is_file() && path.join("skills").is_dir()
}

fn validate_root(path: &Path) -> Result<PathBuf> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if is_mold_root(&canonical) {
        Ok(canonical)
    } else {
        bail!(
            "{} does not contain plugin.json and skills/",
            canonical.display()
        )
    }
}
