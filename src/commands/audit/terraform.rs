//! GCP Terraform root discovery and audit checks.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use regex::Regex;

use super::{AuditFinding, AuditSeverity, rel_str, walk_files};

/// Discovers Terraform root directories (`infra/gcp`, `infra/*`, `terraform`, or `.`).
#[must_use]
pub(crate) fn discover_terraform_roots(project_root: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let candidates = [
        project_root.join("infra/gcp"),
        project_root.join("terraform"),
    ];
    for dir in candidates {
        if (dir.join("terraform.tf").is_file() || dir.join("main.tf").is_file())
            && !roots.contains(&dir)
        {
            roots.push(dir);
        }
    }
    let infra_dir = project_root.join("infra");
    if let Ok(entries) = fs::read_dir(&infra_dir) {
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("terraform.tf").is_file())
            .collect();
        subdirs.sort();
        for dir in subdirs {
            if !roots.contains(&dir) {
                roots.push(dir);
            }
        }
    }
    if project_root.join("terraform.tf").is_file() && !roots.contains(&project_root.to_path_buf()) {
        roots.push(project_root.to_path_buf());
    }
    roots
}

pub(super) fn audit_terraform(
    project_root: &Path,
    tf_root: &Path,
    findings: &mut Vec<AuditFinding>,
) {
    let main_tf_path = tf_root.join("main.tf");
    if let Ok(main_tf) = fs::read_to_string(&main_tf_path)
        && main_tf.contains("google_project_service")
        && let Ok(re) = Regex::new(r"disable_on_destroy\s*=\s*false")
        && !re.is_match(&main_tf)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "terraform".to_owned(),
            message: "`google_project_service` must set `disable_on_destroy = false` so teardown never disables project-wide APIs.".to_owned(),
            file: Some(rel_str(project_root, &main_tf_path)),
        });
    }

    if !tf_root.join("scripts/setup.sh").is_file() || !tf_root.join("scripts/teardown.sh").is_file()
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "terraform".to_owned(),
            message:
                "Terraform GCP stack must include both `scripts/setup.sh` and `scripts/teardown.sh`."
                    .to_owned(),
            file: Some(rel_str(project_root, tf_root)),
        });
    }

    let tests_dir = tf_root.join("tests");
    let has_tf_tests = tests_dir.is_dir()
        && walk_files(&tests_dir)
            .iter()
            .any(|p| p.to_string_lossy().ends_with(".tftest.hcl"));
    if !has_tf_tests {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "terraform".to_owned(),
            message:
                "Add plan-mode `tests/*_unit_test.tftest.hcl` unit tests (with mock_provider)."
                    .to_owned(),
            file: Some(rel_str(project_root, tf_root)),
        });
    }

    for sensitive in ["terraform.tfstate", "terraform.tfvars"] {
        let sensitive_path = tf_root.join(sensitive);
        if sensitive_path.is_file() && is_file_committed_or_unignored(project_root, &sensitive_path)
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "terraform".to_owned(),
                message:
                    "Never commit terraform.tfstate or terraform.tfvars (ensure they are gitignored and commit terraform.tfvars.example instead)."
                        .to_owned(),
                file: Some(rel_str(project_root, &sensitive_path)),
            });
        }
    }
}

fn is_file_committed_or_unignored(project_root: &Path, path: &Path) -> bool {
    let rel = rel_str(project_root, path);
    if project_root.join(".git").exists() {
        let tracked = Command::new("git")
            .args(["ls-files", "--error-unmatch", &rel])
            .current_dir(project_root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if tracked {
            return true;
        }
        let ignored = Command::new("git")
            .args(["check-ignore", "-q", &rel])
            .current_dir(project_root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        return !ignored;
    }

    // Outside a Git repo, treat as safe only if root .gitignore explicitly covers the pattern.
    let gitignore = fs::read_to_string(project_root.join(".gitignore")).unwrap_or_default();
    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if filename.ends_with(".tfstate") {
        !(gitignore.contains("*.tfstate") || gitignore.contains("terraform.tfstate"))
    } else if filename.ends_with(".tfvars") {
        !(gitignore.contains("*.tfvars") || gitignore.contains("terraform.tfvars"))
    } else {
        true
    }
}
