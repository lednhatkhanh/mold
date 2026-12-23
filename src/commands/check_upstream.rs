//! Multi-ecosystem upstream drift checker (`mold check-upstream`).

mod diff;
mod docs;
mod fetchers;
mod types;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use reqwest::Client;
use tokio::sync::Semaphore;

use crate::cli::CheckUpstreamArgs;
use crate::commands::check_skills::scan_skills;

pub use types::{
    CrateSnapshot, DocSnapshot, NodeLtsSnapshot, PackageSnapshot, PortableBaseline,
    QuarantinedRelease, RustStableSnapshot, SkillRepoSnapshot, TerraformSnapshot,
};

use types::{LocalSkillsState, SourcesFile};

const REQUEST_TIMEOUT_SECS: u64 = 20;
const CONCURRENCY: usize = 6;
pub(super) const MIN_RELEASE_AGE_MINUTES: i64 = 1440;
pub(super) const MIN_RELEASE_AGE_SECS: i64 = MIN_RELEASE_AGE_MINUTES * 60;

/// Runs `mold check-upstream`.
///
/// # Errors
///
/// Returns an error if `sources.json` cannot be read or HTTP client initialization fails.
pub async fn run(mold_root: &Path, args: &CheckUpstreamArgs) -> Result<()> {
    let sources_path = mold_root.join("sources.json");
    let baseline_path = mold_root.join("baseline.json");
    let local_state_path = mold_root.join(".mold-local.json");

    let sources: SourcesFile = serde_json::from_str(
        &fs::read_to_string(&sources_path)
            .with_context(|| format!("reading {}", sources_path.display()))?,
    )?;

    let existing_baseline: Option<PortableBaseline> = fs::read_to_string(&baseline_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok());

    let client = Client::builder()
        .user_agent("mold-upstream-checker/2.2")
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .build()?;

    let (live, live_local_skills) =
        build_snapshots(&client, &sources, existing_baseline.as_ref()).await;

    if args.write_baseline {
        let mut portable = live.clone();
        for pkg in portable.packages.values_mut() {
            pkg.quarantined.clear();
        }
        fs::write(
            &baseline_path,
            format!("{}\n", serde_json::to_string_pretty(&portable)?),
        )?;
        fs::write(
            &local_state_path,
            format!("{}\n", serde_json::to_string_pretty(&live_local_skills)?),
        )?;

        let pkg_errors = live.packages.values().filter(|p| p.error.is_some()).count();
        let quarantined_count: usize = live.packages.values().map(|p| p.quarantined.len()).sum();
        let crate_errors = live.crates.values().filter(|c| c.error.is_some()).count();
        let doc_errors = live.docs.values().filter(|d| d.error.is_some()).count();
        let repo_errors = live
            .skill_repos
            .values()
            .filter(|r| r.error.is_some())
            .count();

        println!(
            "Wrote baseline.json + .mold-local.json (Node LTS: {}, Rust: {}, Terraform: {}, packages: {} [{pkg_errors} errors, {quarantined_count} quarantined <24h], crates: {} [{crate_errors} errors], docs: {} [{doc_errors} errors], skillRepos: {} [{repo_errors} errors], local global skills: {}).",
            live.node_lts
                .version
                .as_deref()
                .or(live.node_lts.error.as_deref())
                .unwrap_or("n/a"),
            live.rust_stable
                .as_ref()
                .and_then(|r| r.version.as_deref())
                .unwrap_or("n/a"),
            live.terraform
                .as_ref()
                .and_then(|t| t.version.as_deref())
                .unwrap_or("n/a"),
            live.packages.len(),
            live.crates.len(),
            live.docs.len(),
            live.skill_repos.len(),
            live_local_skills.names.len(),
        );
        return Ok(());
    }

    let Some(baseline) = existing_baseline else {
        bail!("No baseline.json found. Run `mold check-upstream --write-baseline` first.");
    };

    let prev_local: Option<LocalSkillsState> = fs::read_to_string(&local_state_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok());

    let report = diff::diff_snapshots(&baseline, &live, prev_local.as_ref(), &live_local_skills);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", diff::format_diff_markdown(&report));
    }
    Ok(())
}

async fn build_snapshots(
    client: &Client,
    sources: &SourcesFile,
    existing: Option<&PortableBaseline>,
) -> (PortableBaseline, LocalSkillsState) {
    let now = Timestamp::now();
    let sem = Arc::new(Semaphore::new(CONCURRENCY));

    let node_fut = fetchers::check_node_lts(client, &sources.node_lts_url);
    let rust_fut = async {
        match sources.rust_channel_url.as_deref() {
            Some(url) => Some(fetchers::check_rust_stable(client, url).await),
            None => None,
        }
    };
    let tf_fut = async {
        match sources.terraform.as_ref() {
            Some(tf) => Some(fetchers::check_terraform(client, tf).await),
            None => None,
        }
    };

    let mut pkg_tasks = Vec::new();
    for pkg in &sources.packages {
        let client = client.clone();
        let pkg = pkg.clone();
        let prev = existing.and_then(|b| b.packages.get(&pkg.name)).cloned();
        let sem = Arc::clone(&sem);
        pkg_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            fetchers::check_package(&client, &pkg, prev.as_ref(), now).await
        }));
    }

    let mut crate_tasks = Vec::new();
    for cr in &sources.crates {
        let client = client.clone();
        let cr = cr.clone();
        let sem = Arc::clone(&sem);
        crate_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            fetchers::check_crate(&client, &cr, now).await
        }));
    }

    let mut doc_tasks = Vec::new();
    for doc in &sources.docs {
        let client = client.clone();
        let doc = doc.clone();
        let sem = Arc::clone(&sem);
        doc_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            docs::check_doc(&client, &doc).await
        }));
    }

    let mut repo_tasks = Vec::new();
    for repo in &sources.skill_repos {
        if repo.github_repo.is_none() {
            continue;
        }
        let client = client.clone();
        let repo = repo.clone();
        let sem = Arc::clone(&sem);
        repo_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            docs::check_skill_repo(&client, &repo).await
        }));
    }

    let (node_lts, rust_stable, terraform) = tokio::join!(node_fut, rust_fut, tf_fut);

    let mut packages = BTreeMap::new();
    for task in pkg_tasks {
        if let Ok(snap) = task.await {
            packages.insert(snap.name.clone(), snap);
        }
    }

    let mut crates = BTreeMap::new();
    for task in crate_tasks {
        if let Ok(snap) = task.await {
            crates.insert(snap.name.clone(), snap);
        }
    }

    let mut docs_map = BTreeMap::new();
    for task in doc_tasks {
        if let Ok(snap) = task.await {
            docs_map.insert(snap.id.clone(), snap);
        }
    }

    let mut skill_repos = BTreeMap::new();
    for task in repo_tasks {
        if let Ok(Some(snap)) = task.await {
            skill_repos.insert(snap.id.clone(), snap);
        }
    }

    let skills_report = scan_skills(None, false);
    let generated_at = now.to_string();

    (
        PortableBaseline {
            generated_at: generated_at.clone(),
            node_lts,
            rust_stable,
            terraform,
            packages,
            crates,
            docs: docs_map,
            skill_repos,
        },
        LocalSkillsState {
            generated_at,
            names: skills_report
                .global_skills
                .into_iter()
                .map(|s| s.name)
                .collect(),
            duplicates: skills_report
                .global_duplicates
                .into_iter()
                .map(|s| s.name)
                .collect(),
        },
    )
}
