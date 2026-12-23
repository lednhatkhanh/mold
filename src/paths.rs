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
    let env_root = env::var("MOLD_ROOT").ok();
    let exe = env::current_exe().ok();
    let home = home_dir();
    let cwd = env::current_dir().ok();
    resolve_mold_root_from(
        explicit,
        env_root.as_deref(),
        exe.as_deref(),
        home.as_deref(),
        cwd.as_deref(),
    )
}

pub(crate) fn resolve_mold_root_from(
    explicit: Option<&Path>,
    env_mold_root: Option<&str>,
    current_exe: Option<&Path>,
    home: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return validate_root(path)
            .with_context(|| format!("invalid --mold-root {}", path.display()));
    }

    if let Some(env_root) = env_mold_root
        && !env_root.trim().is_empty()
    {
        let p = PathBuf::from(env_root);
        if let Ok(valid) = validate_root(&p) {
            return Ok(valid);
        }
    }

    if let Some(exe) = current_exe {
        let canonical_exe = fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
        for ancestor in canonical_exe.ancestors().skip(1) {
            if is_mold_root(ancestor) {
                return Ok(ancestor.to_path_buf());
            }
        }
    }

    if let Some(home) = home {
        let linked = home
            .join(".gemini")
            .join("config")
            .join("plugins")
            .join("mold");
        if let Ok(valid) = validate_root(&linked) {
            return Ok(valid);
        }
    }

    if let Some(cwd) = cwd
        && let Ok(valid) = validate_root(cwd)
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_valid_root(dir: &Path) {
        fs::create_dir_all(dir.join("skills")).expect("skills dir");
        fs::write(dir.join("plugin.json"), "{}\n").expect("plugin.json");
    }

    #[test]
    fn resolve_mold_root_respects_precedence_and_fallbacks() {
        let tmp = TempDir::new().expect("tempdir");
        let explicit_dir = tmp.path().join("explicit");
        let env_dir = tmp.path().join("env-root");
        let home_dir = tmp.path().join("home");
        let linked_dir = home_dir.join(".gemini/config/plugins/mold");
        let cwd_dir = tmp.path().join("cwd");

        make_valid_root(&explicit_dir);
        make_valid_root(&env_dir);
        make_valid_root(&linked_dir);
        make_valid_root(&cwd_dir);

        // 1. Explicit wins over everything
        let got = resolve_mold_root_from(
            Some(&explicit_dir),
            Some(env_dir.to_str().expect("utf8")),
            None,
            Some(&home_dir),
            Some(&cwd_dir),
        )
        .expect("explicit root");
        assert_eq!(got, fs::canonicalize(&explicit_dir).expect("canon"));

        // 2. MOLD_ROOT env wins over home symlink and cwd
        let got = resolve_mold_root_from(
            None,
            Some(env_dir.to_str().expect("utf8")),
            None,
            Some(&home_dir),
            Some(&cwd_dir),
        )
        .expect("env root");
        assert_eq!(got, fs::canonicalize(&env_dir).expect("canon"));

        // 3. Invalid MOLD_ROOT falls through to ~/.gemini/config/plugins/mold
        let got = resolve_mold_root_from(
            None,
            Some("/nonexistent/mold-path"),
            None,
            Some(&home_dir),
            Some(&cwd_dir),
        )
        .expect("home linked root");
        assert_eq!(got, fs::canonicalize(&linked_dir).expect("canon"));

        // 4. Explicit invalid root errors immediately without falling back
        let err = resolve_mold_root_from(
            Some(&tmp.path().join("missing")),
            Some(env_dir.to_str().expect("utf8")),
            None,
            Some(&home_dir),
            Some(&cwd_dir),
        );
        assert!(err.is_err(), "invalid explicit --mold-root must fail");
    }

    #[cfg(unix)]
    #[test]
    fn bin_mold_launcher_handles_paths_and_args_with_spaces() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;
        use std::thread;
        use std::time::Duration;

        let tmp = TempDir::new().expect("tempdir");
        let root = tmp.path().join("dir with spaces").join("mold plugin");
        fs::create_dir_all(root.join("bin")).expect("bin dir");
        fs::create_dir_all(root.join("src")).expect("src dir");
        fs::create_dir_all(root.join("target/release")).expect("release dir");

        let launcher_src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin/mold");
        let launcher_dst = root.join("bin/mold");
        fs::copy(&launcher_src, &launcher_dst).expect("copy bin/mold");
        fs::set_permissions(&launcher_dst, fs::Permissions::from_mode(0o755)).expect("chmod");

        fs::write(root.join("Cargo.toml"), "[package]\nname = \"mold\"\n").expect("Cargo.toml");
        fs::write(root.join("Cargo.lock"), "version = 4\n").expect("Cargo.lock");
        fs::write(
            root.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"stable\"\n",
        )
        .expect("rust-toolchain.toml");
        fs::write(root.join("src/main.rs"), "fn main() {}\n").expect("main.rs");

        // Ensure release stub is strictly newer than manifests & src/
        thread::sleep(Duration::from_millis(1100));
        let bin_stub = root.join("target/release/mold");
        fs::write(
            &bin_stub,
            "#!/usr/bin/env sh\nprintf 'ROOT=%s|ARG1=%s|ARG2=%s\\n' \"$MOLD_ROOT\" \"$1\" \"$2\"\n",
        )
        .expect("bin stub");
        fs::set_permissions(&bin_stub, fs::Permissions::from_mode(0o755)).expect("chmod stub");

        let out = Command::new(&launcher_dst)
            .args(["audit", "project with spaces"])
            .output()
            .expect("run bin/mold fast path");
        assert!(out.status.success(), "fast path failed: {out:?}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let canon_root = fs::canonicalize(&root).expect("canon root");
        assert_eq!(
            stdout.trim(),
            format!(
                "ROOT={}|ARG1=audit|ARG2=project with spaces",
                canon_root.display()
            )
        );

        // Touch Cargo.lock so it is newer than target/release/mold -> must invoke `cargo build`
        thread::sleep(Duration::from_millis(1100));
        fs::write(root.join("Cargo.lock"), "version = 4\n# touched\n").expect("touch Cargo.lock");

        let fake_bin = tmp.path().join("fake bin");
        fs::create_dir_all(&fake_bin).expect("fake bin");
        let cargo_marker = tmp.path().join("cargo-invoked.txt");
        let fake_cargo = fake_bin.join("cargo");
        fs::write(
            &fake_cargo,
            format!(
                "#!/usr/bin/env sh\nprintf '%s' \"$*\" > \"{}\"\n",
                cargo_marker.display()
            ),
        )
        .expect("fake cargo");
        fs::set_permissions(&fake_cargo, fs::Permissions::from_mode(0o755))
            .expect("chmod fake cargo");

        let path_env = format!(
            "{}:{}",
            fake_bin.display(),
            env::var("PATH").unwrap_or_default()
        );
        let out = Command::new(&launcher_dst)
            .arg("check-skills")
            .env("PATH", path_env)
            .output()
            .expect("run bin/mold stale path");
        assert!(out.status.success(), "stale path failed: {out:?}");
        let cargo_args = fs::read_to_string(&cargo_marker).expect("cargo marker written");
        assert!(
            cargo_args.contains(&canon_root.join("Cargo.toml").display().to_string()),
            "expected cargo build with space-safe manifest path, got: {cargo_args}"
        );
    }
}
