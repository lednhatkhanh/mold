//! Pure baseline-vs-live drift diffing and Markdown report formatting.

use std::collections::BTreeSet;

use super::MIN_RELEASE_AGE_MINUTES;
use super::types::{DiffChanges, DriftReport, LocalSkillsState, PortableBaseline};

pub(super) fn diff_snapshots(
    baseline: &PortableBaseline,
    live: &PortableBaseline,
    prev_local: Option<&LocalSkillsState>,
    live_local: &LocalSkillsState,
) -> DriftReport {
    let mut changes = DiffChanges::default();

    if let Some(err) = &live.node_lts.error {
        changes
            .errors
            .push(format!("Node LTS ({}): {err}", live.node_lts.url));
    } else if live.node_lts.version != baseline.node_lts.version
        && let Some(to) = &live.node_lts.version
    {
        changes.node_lts.push(format!(
            "Node.js LTS: `{}` → `{to}` ({})",
            baseline.node_lts.version.as_deref().unwrap_or("none"),
            live.node_lts.codename.as_deref().unwrap_or("unknown")
        ));
    }

    if let Some(live_rust) = &live.rust_stable {
        if let Some(err) = &live_rust.error {
            changes
                .errors
                .push(format!("Rust stable ({}): {err}", live_rust.url));
        } else if let Some(to) = &live_rust.version {
            let from = baseline
                .rust_stable
                .as_ref()
                .and_then(|r| r.version.as_deref());
            if from != Some(to.as_str()) {
                changes.rust_stable.push(format!(
                    "Rust stable: `{}` → `{to}`",
                    from.unwrap_or("none")
                ));
            }
        }
    }

    if let Some(live_tf) = &live.terraform {
        if let Some(err) = &live_tf.error {
            changes.errors.push(format!("Terraform: {err}"));
        } else {
            let base_ver = baseline
                .terraform
                .as_ref()
                .and_then(|t| t.version.as_deref());
            if let Some(to) = &live_tf.version
                && base_ver != Some(to.as_str())
            {
                changes.terraform.push(format!(
                    "terraform: `{}` → `{to}`",
                    base_ver.unwrap_or("none")
                ));
            }
            for (id, ver) in &live_tf.providers {
                let prev = baseline
                    .terraform
                    .as_ref()
                    .and_then(|t| t.providers.get(id))
                    .map(String::as_str);
                if prev != Some(ver.as_str()) {
                    changes
                        .terraform
                        .push(format!("{id}: `{}` → `{ver}`", prev.unwrap_or("none")));
                }
            }
        }
    }

    // Crates
    let crate_names: BTreeSet<&str> = baseline
        .crates
        .keys()
        .chain(live.crates.keys())
        .map(String::as_str)
        .collect();
    for name in crate_names {
        match (baseline.crates.get(name), live.crates.get(name)) {
            (_, None) => changes.crates.push(format!("**{name}**: removed")),
            (_, Some(curr)) if curr.error.is_some() => {
                if let Some(err) = &curr.error {
                    changes.errors.push(format!("Crate {name}: {err}"));
                }
            }
            (None, Some(curr)) => {
                changes.crates.push(format!(
                    "**{name}**: added (`{}`)",
                    curr.version.as_deref().unwrap_or("?")
                ));
            }
            (Some(prev), Some(curr)) => {
                let feat_changed = prev.watched_features != curr.watched_features;
                if prev.version != curr.version || feat_changed {
                    let mut line = format!(
                        "**{name}**: `{}` → `{}`",
                        prev.version.as_deref().unwrap_or("none"),
                        curr.version.as_deref().unwrap_or("none")
                    );
                    if feat_changed {
                        line.push_str(&format!(
                            " (watchedFeatures: `{:?}` → `{:?}`)",
                            prev.watched_features.as_deref().unwrap_or(&[]),
                            curr.watched_features.as_deref().unwrap_or(&[])
                        ));
                    }
                    changes.crates.push(line);
                }
            }
        }
    }

    // Packages
    let pkg_names: BTreeSet<&str> = baseline
        .packages
        .keys()
        .chain(live.packages.keys())
        .map(String::as_str)
        .collect();
    for name in pkg_names {
        match (baseline.packages.get(name), live.packages.get(name)) {
            (_, None) => changes.packages.push(format!("**{name}**: removed")),
            (_, Some(curr)) if curr.error.is_some() => {
                if let Some(err) = &curr.error {
                    changes.errors.push(format!("Package {name}: {err}"));
                }
            }
            (prev_opt, Some(curr)) => {
                for (tag, q) in &curr.quarantined {
                    let resolved = curr
                        .versions
                        .get(tag)
                        .map(|v| format!(" (using mature `{v}`)"))
                        .unwrap_or_default();
                    changes.quarantined.push(format!(
                        "**{name}** `{tag}`: `{}` published {}{resolved}",
                        q.version, q.published_at
                    ));
                }
                match prev_opt {
                    None => changes
                        .packages
                        .push(format!("**{name}**: added (`{:?}`)", curr.versions)),
                    Some(prev) => {
                        let skills_changed = prev.pnpm_skills != curr.pnpm_skills;
                        if prev.versions != curr.versions || skills_changed {
                            let pin_tag = if curr.pinned_unstable == Some(true) {
                                " [pinned unstable]"
                            } else {
                                ""
                            };
                            let mut line = format!(
                                "**{name}**{pin_tag}: `{:?}` → `{:?}`",
                                prev.versions, curr.versions
                            );
                            if skills_changed {
                                line.push_str(&format!(
                                    " (pnpmSkills: `{:?}` → `{:?}`)",
                                    prev.pnpm_skills.as_deref().unwrap_or(&[]),
                                    curr.pnpm_skills.as_deref().unwrap_or(&[])
                                ));
                            }
                            changes.packages.push(line);
                        }
                    }
                }
            }
        }
    }

    // Docs
    let doc_ids: BTreeSet<&str> = baseline
        .docs
        .keys()
        .chain(live.docs.keys())
        .map(String::as_str)
        .collect();
    for id in doc_ids {
        match (baseline.docs.get(id), live.docs.get(id)) {
            (_, None) => changes.docs.push(format!("**{id}**: removed")),
            (_, Some(curr)) if curr.error.is_some() => {
                if let Some(err) = &curr.error {
                    changes
                        .errors
                        .push(format!("Doc {id} ({}): {err}", curr.url));
                }
            }
            (None, Some(curr)) => changes.docs.push(format!("**{id}**: added ({})", curr.url)),
            (Some(prev), Some(curr)) => {
                if prev.hash != curr.hash || prev.last_updated != curr.last_updated {
                    let updated = if prev.last_updated != curr.last_updated {
                        format!(
                            " (lastUpdated: `{}` → `{}`)",
                            prev.last_updated.as_deref().unwrap_or("null"),
                            curr.last_updated.as_deref().unwrap_or("null")
                        )
                    } else {
                        String::new()
                    };
                    changes
                        .docs
                        .push(format!("**{id}**{updated}: {}", curr.url));
                }
            }
        }
    }

    // Skill repos
    let repo_ids: BTreeSet<&str> = baseline
        .skill_repos
        .keys()
        .chain(live.skill_repos.keys())
        .map(String::as_str)
        .collect();
    for id in repo_ids {
        match (baseline.skill_repos.get(id), live.skill_repos.get(id)) {
            (_, None) => changes.skill_repos.push(format!("**{id}**: removed")),
            (_, Some(curr)) if curr.error.is_some() => {
                if let Some(err) = &curr.error {
                    changes
                        .errors
                        .push(format!("Skill repo {id} ({}): {err}", curr.github_repo));
                }
            }
            (None, Some(curr)) => changes.skill_repos.push(format!(
                "**{id}** (`{}`): added (`{}`)",
                curr.github_repo,
                curr.head_sha.as_deref().unwrap_or("?")
            )),
            (Some(prev), Some(curr)) => {
                if curr.head_sha.is_some() && prev.head_sha != curr.head_sha {
                    let date_suffix = curr
                        .committed_at
                        .as_deref()
                        .map(|d| format!(" ({d})"))
                        .unwrap_or_default();
                    changes.skill_repos.push(format!(
                        "**{id}** (`{}`): `{}` → `{}`{date_suffix}",
                        curr.github_repo,
                        prev.head_sha.as_deref().unwrap_or("none"),
                        curr.head_sha.as_deref().unwrap_or("none")
                    ));
                }
            }
        }
    }

    // Local Antigravity global skill drift
    if let Some(prev) = prev_local {
        let prev_set: BTreeSet<&str> = prev.names.iter().map(String::as_str).collect();
        let curr_set: BTreeSet<&str> = live_local.names.iter().map(String::as_str).collect();
        let added: Vec<String> = curr_set
            .difference(&prev_set)
            .map(|s| format!("`{s}`"))
            .collect();
        let removed: Vec<String> = prev_set
            .difference(&curr_set)
            .map(|s| format!("`{s}`"))
            .collect();
        if !added.is_empty() {
            changes
                .global_skills
                .push(format!("Added globally: {}", added.join(", ")));
        }
        if !removed.is_empty() {
            changes
                .global_skills
                .push(format!("Removed globally: {}", removed.join(", ")));
        }
    }

    let has_drift = !changes.node_lts.is_empty()
        || !changes.rust_stable.is_empty()
        || !changes.terraform.is_empty()
        || !changes.packages.is_empty()
        || !changes.crates.is_empty()
        || !changes.docs.is_empty()
        || !changes.skill_repos.is_empty()
        || !changes.global_skills.is_empty()
        || !changes.errors.is_empty();

    DriftReport {
        has_drift,
        baseline_generated_at: Some(baseline.generated_at.clone()),
        checked_at: live.generated_at.clone(),
        changes,
    }
}

pub(super) fn format_diff_markdown(diff: &DriftReport) -> String {
    let mut lines = Vec::new();
    if !diff.has_drift {
        lines.push(format!(
            "No upstream drift detected (baseline: {}, checked: {}).",
            diff.baseline_generated_at.as_deref().unwrap_or("unknown"),
            diff.checked_at
        ));
        if !diff.changes.quarantined.is_empty() {
            lines.push(String::new());
            lines.push(format!(
                "## Quarantined Releases (< {MIN_RELEASE_AGE_MINUTES}m maturity — held back from baseline.json)"
            ));
            for q in &diff.changes.quarantined {
                lines.push(format!("- {q}"));
            }
        }
        return lines.join("\n");
    }

    lines.push("# Mold Upstream Drift Report".to_owned());
    lines.push(String::new());
    lines.push(format!(
        "- **Baseline:** {}",
        diff.baseline_generated_at.as_deref().unwrap_or("none")
    ));
    lines.push(format!("- **Checked:** {}", diff.checked_at));
    lines.push(String::new());

    let runtime_changes: Vec<String> = diff
        .changes
        .node_lts
        .iter()
        .chain(&diff.changes.rust_stable)
        .chain(&diff.changes.terraform)
        .cloned()
        .collect();

    let sections: [(&str, &[String]); 7] = [
        ("Runtime & Toolchain Releases", &runtime_changes),
        ("Rust Crate Changes (crates.io)", &diff.changes.crates),
        (
            "Package Version & Native Skills Changes",
            &diff.changes.packages,
        ),
        (
            "Official Skill Repository Changes",
            &diff.changes.skill_repos,
        ),
        ("Documentation & AI Guide Changes", &diff.changes.docs),
        ("Local Global Skill Drift", &diff.changes.global_skills),
        ("Fetch Errors / Broken URLs", &diff.changes.errors),
    ];

    for (title, items) in sections {
        if items.is_empty() {
            continue;
        }
        lines.push(format!("## {title}"));
        for item in items {
            lines.push(format!("- {item}"));
        }
        lines.push(String::new());
    }

    if !diff.changes.quarantined.is_empty() {
        lines.push(format!(
            "## Quarantined Releases (< {MIN_RELEASE_AGE_MINUTES}m maturity — held back from baseline.json)"
        ));
        for q in &diff.changes.quarantined {
            lines.push(format!("- {q}"));
        }
        lines.push(String::new());
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::check_upstream::types::{
        CrateSnapshot, NodeLtsSnapshot, PackageSnapshot, QuarantinedRelease, RustStableSnapshot,
    };
    use std::collections::BTreeMap;

    fn sample_baseline() -> PortableBaseline {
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
        PortableBaseline {
            generated_at: "2026-12-23T00:00:00Z".to_owned(),
            node_lts: NodeLtsSnapshot {
                url: "https://nodejs.org/dist/index.json".to_owned(),
                version: Some("v26.15.1".to_owned()),
                major: Some(26),
                codename: Some("Lithium".to_owned()),
                date: Some("2026-12-17".to_owned()),
                error: None,
            },
            rust_stable: Some(RustStableSnapshot {
                url: "https://static.rust-lang.org/dist/channel-rust-stable.toml".to_owned(),
                version: Some("1.100.1".to_owned()),
                edition: Some("2024".to_owned()),
                date: Some("2026-11-27".to_owned()),
                error: None,
            }),
            terraform: None,
            packages,
            crates,
            docs: BTreeMap::new(),
            skill_repos: BTreeMap::new(),
        }
    }

    #[test]
    fn diff_snapshots_reports_clean_and_drift_states() {
        let base = sample_baseline();
        let local = LocalSkillsState {
            generated_at: "2026-12-24T00:00:00Z".to_owned(),
            names: vec!["postgres".to_owned()],
            duplicates: Vec::new(),
        };

        // Identical snapshot -> no drift
        let clean = diff_snapshots(&base, &base, Some(&local), &local);
        assert!(!clean.has_drift);
        assert!(format_diff_markdown(&clean).contains("No upstream drift detected"));

        // Drift across runtime, crate, package, and quarantined release
        let mut live = base.clone();
        live.node_lts.version = Some("v26.16.0".to_owned());
        live.crates.get_mut("axum").expect("axum").version = Some("0.8.10".to_owned());
        live.packages
            .get_mut("next")
            .expect("next")
            .quarantined
            .insert(
                "latest".to_owned(),
                QuarantinedRelease {
                    version: "16.5.4".to_owned(),
                    published_at: "2026-12-24T11:00:00Z".to_owned(),
                },
            );

        let report = diff_snapshots(&base, &live, Some(&local), &local);
        assert!(report.has_drift);
        assert_eq!(report.changes.node_lts.len(), 1);
        assert_eq!(report.changes.crates.len(), 1);
        assert_eq!(report.changes.quarantined.len(), 1);
        let md = format_diff_markdown(&report);
        assert!(md.contains("v26.15.1"));
        assert!(md.contains("0.8.10"));
        assert!(md.contains("Quarantined Releases"));
    }
}
