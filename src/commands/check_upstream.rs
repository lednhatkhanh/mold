//! Multi-ecosystem upstream drift checker (`mold check-upstream`).

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use regex::Regex;
use reqwest::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::cli::CheckUpstreamArgs;
use crate::commands::check_skills::scan_skills;

const REQUEST_TIMEOUT_SECS: u64 = 20;
const CONCURRENCY: usize = 6;
const MIN_RELEASE_AGE_MINUTES: i64 = 1440;
const MIN_RELEASE_AGE_SECS: i64 = MIN_RELEASE_AGE_MINUTES * 60;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourcesFile {
    node_lts_url: String,
    rust_channel_url: Option<String>,
    terraform: Option<TerraformSource>,
    packages: Vec<PackageSource>,
    #[serde(default)]
    crates: Vec<CrateSource>,
    docs: Vec<DocSource>,
    #[serde(default)]
    skill_repos: Vec<SkillRepoSource>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageSource {
    name: String,
    dist_tags: Vec<String>,
    pinned_unstable: bool,
    check_pnpm_skills: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CrateSource {
    name: String,
    watch_feature_pattern: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerraformSource {
    checkpoint_url: String,
    providers: Vec<TerraformProviderSource>,
}

#[derive(Debug, Clone, Deserialize)]
struct TerraformProviderSource {
    id: String,
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct DocSource {
    id: String,
    url: String,
    kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillRepoSource {
    id: String,
    github_repo: Option<String>,
}

/// Portable upstream baseline persisted in `baseline.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBaseline {
    /// ISO 8601 UTC timestamp when baseline was generated.
    pub generated_at: String,
    /// Node.js active LTS snapshot.
    pub node_lts: NodeLtsSnapshot,
    /// Rust stable channel snapshot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rust_stable: Option<RustStableSnapshot>,
    /// Terraform CLI & providers snapshot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terraform: Option<TerraformSnapshot>,
    /// npm package snapshots keyed by package name.
    pub packages: BTreeMap<String, PackageSnapshot>,
    /// crates.io snapshots keyed by crate name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub crates: BTreeMap<String, CrateSnapshot>,
    /// Official documentation snapshots keyed by doc ID.
    pub docs: BTreeMap<String, DocSnapshot>,
    /// Official skill repository snapshots keyed by ID.
    #[serde(default)]
    pub skill_repos: BTreeMap<String, SkillRepoSnapshot>,
}

/// Node.js LTS release snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeLtsSnapshot {
    /// Upstream index URL.
    pub url: String,
    /// Version string (e.g. `v26.15.1`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Major version number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub major: Option<u32>,
    /// LTS codename.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codename: Option<String>,
    /// Release date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Rust stable channel snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RustStableSnapshot {
    /// Channel manifest URL.
    pub url: String,
    /// Rust version (e.g. `1.100.1`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Active Rust edition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// Channel release date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Terraform CLI and provider versions snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformSnapshot {
    /// Terraform CLI version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Provider versions keyed by `<namespace>/<type>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub providers: BTreeMap<String, String>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A release held back by the 24-hour supply-chain quarantine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedRelease {
    /// Newly published version string.
    pub version: String,
    /// ISO 8601 publish timestamp.
    pub published_at: String,
}

/// npm package snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSnapshot {
    /// npm package name.
    pub name: String,
    /// Whether unstable `0.x`/prerelease versions must be exact-pinned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_unstable: Option<bool>,
    /// Resolved mature dist-tag versions.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    /// Quarantined `< 24h` releases (never persisted to `baseline.json`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quarantined: BTreeMap<String, QuarantinedRelease>,
    /// Detected pnpm 12 native skills.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pnpm_skills: Option<Vec<String>>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// crates.io snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrateSnapshot {
    /// Crate name.
    pub name: String,
    /// Latest mature stable version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Watched feature names matching `watchFeaturePattern`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watched_features: Option<Vec<String>>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Documentation URL snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSnapshot {
    /// Doc identifier.
    pub id: String,
    /// Doc URL.
    pub url: String,
    /// HTTP status code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Extracted `lastUpdated` frontmatter value.
    pub last_updated: Option<String>,
    /// 16-hex-char SHA-256 prefix of normalized content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Official skill repository snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRepoSnapshot {
    /// Repo identifier.
    pub id: String,
    /// GitHub `owner/repo`.
    pub github_repo: String,
    /// Short 12-char commit SHA.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    /// ISO 8601 commit timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committed_at: Option<String>,
    /// Optional fetch error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalSkillsState {
    generated_at: String,
    names: Vec<String>,
    duplicates: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DriftReport {
    has_drift: bool,
    baseline_generated_at: Option<String>,
    checked_at: String,
    changes: DiffChanges,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiffChanges {
    node_lts: Vec<String>,
    rust_stable: Vec<String>,
    terraform: Vec<String>,
    packages: Vec<String>,
    crates: Vec<String>,
    docs: Vec<String>,
    skill_repos: Vec<String>,
    global_skills: Vec<String>,
    quarantined: Vec<String>,
    errors: Vec<String>,
}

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

    let report = diff_snapshots(&baseline, &live, prev_local.as_ref(), &live_local_skills);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", format_diff_markdown(&report));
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

    let node_fut = check_node_lts(client, &sources.node_lts_url);
    let rust_fut = async {
        match sources.rust_channel_url.as_deref() {
            Some(url) => Some(check_rust_stable(client, url).await),
            None => None,
        }
    };
    let tf_fut = async {
        match sources.terraform.as_ref() {
            Some(tf) => Some(check_terraform(client, tf).await),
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
            check_package(&client, &pkg, prev.as_ref(), now).await
        }));
    }

    let mut crate_tasks = Vec::new();
    for cr in &sources.crates {
        let client = client.clone();
        let cr = cr.clone();
        let sem = Arc::clone(&sem);
        crate_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            check_crate(&client, &cr, now).await
        }));
    }

    let mut doc_tasks = Vec::new();
    for doc in &sources.docs {
        let client = client.clone();
        let doc = doc.clone();
        let sem = Arc::clone(&sem);
        doc_tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            check_doc(&client, &doc).await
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
            check_skill_repo(&client, &repo).await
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

    let mut docs = BTreeMap::new();
    for task in doc_tasks {
        if let Ok(snap) = task.await {
            docs.insert(snap.id.clone(), snap);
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
            docs,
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

async fn check_node_lts(client: &Client, url: &str) -> NodeLtsSnapshot {
    let resp = match client.get(url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            return NodeLtsSnapshot {
                url: url.to_owned(),
                version: None,
                major: None,
                codename: None,
                date: None,
                error: Some(format!("HTTP {}", r.status().as_u16())),
            };
        }
        Err(err) => {
            return NodeLtsSnapshot {
                url: url.to_owned(),
                version: None,
                major: None,
                codename: None,
                date: None,
                error: Some(err.to_string()),
            };
        }
    };

    let releases: Vec<Value> = match resp.json().await {
        Ok(v) => v,
        Err(err) => {
            return NodeLtsSnapshot {
                url: url.to_owned(),
                version: None,
                major: None,
                codename: None,
                date: None,
                error: Some(err.to_string()),
            };
        }
    };

    for entry in releases {
        if let Some(codename) = entry.get("lts").and_then(Value::as_str)
            && !codename.is_empty()
            && let Some(version) = entry.get("version").and_then(Value::as_str)
        {
            let major = version
                .trim_start_matches('v')
                .split('.')
                .next()
                .and_then(|s| s.parse::<u32>().ok());
            return NodeLtsSnapshot {
                url: url.to_owned(),
                version: Some(version.to_owned()),
                major,
                codename: Some(codename.to_owned()),
                date: entry.get("date").and_then(Value::as_str).map(str::to_owned),
                error: None,
            };
        }
    }

    NodeLtsSnapshot {
        url: url.to_owned(),
        version: None,
        major: None,
        codename: None,
        date: None,
        error: Some("No active LTS release found".to_owned()),
    }
}

async fn check_rust_stable(client: &Client, url: &str) -> RustStableSnapshot {
    let text = match client.get(url).send().await {
        Ok(r) if r.status().is_success() => match r.text().await {
            Ok(t) => t,
            Err(err) => {
                return RustStableSnapshot {
                    url: url.to_owned(),
                    version: None,
                    edition: None,
                    date: None,
                    error: Some(err.to_string()),
                };
            }
        },
        Ok(r) => {
            return RustStableSnapshot {
                url: url.to_owned(),
                version: None,
                edition: None,
                date: None,
                error: Some(format!("HTTP {}", r.status().as_u16())),
            };
        }
        Err(err) => {
            return RustStableSnapshot {
                url: url.to_owned(),
                version: None,
                edition: None,
                date: None,
                error: Some(err.to_string()),
            };
        }
    };

    let version = Regex::new(r#"\[pkg\.rust\]\s+version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"#)
        .ok()
        .and_then(|re| re.captures(&text))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned());
    let date = Regex::new(r#"(?m)^date\s*=\s*"([^"]+)""#)
        .ok()
        .and_then(|re| re.captures(&text))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned());

    match version {
        Some(v) => RustStableSnapshot {
            url: url.to_owned(),
            version: Some(v),
            edition: Some("2024".to_owned()),
            date,
            error: None,
        },
        None => RustStableSnapshot {
            url: url.to_owned(),
            version: None,
            edition: None,
            date: None,
            error: Some("Could not parse Rust stable version".to_owned()),
        },
    }
}

async fn check_terraform(client: &Client, tf: &TerraformSource) -> TerraformSnapshot {
    let cli_version = match client.get(&tf.checkpoint_url).send().await {
        Ok(r) if r.status().is_success() => match r.json::<Value>().await {
            Ok(v) => v
                .get("current_version")
                .and_then(Value::as_str)
                .map(str::to_owned),
            Err(err) => {
                return TerraformSnapshot {
                    version: None,
                    providers: BTreeMap::new(),
                    error: Some(err.to_string()),
                };
            }
        },
        Ok(r) => {
            return TerraformSnapshot {
                version: None,
                providers: BTreeMap::new(),
                error: Some(format!("Terraform checkpoint HTTP {}", r.status().as_u16())),
            };
        }
        Err(err) => {
            return TerraformSnapshot {
                version: None,
                providers: BTreeMap::new(),
                error: Some(err.to_string()),
            };
        }
    };

    let mut providers = BTreeMap::new();
    for p in &tf.providers {
        match client.get(&p.url).send().await {
            Ok(r) if r.status().is_success() => {
                if let Ok(v) = r.json::<Value>().await
                    && let Some(ver) = v.get("version").and_then(Value::as_str)
                {
                    providers.insert(p.id.clone(), ver.to_owned());
                }
            }
            Ok(r) => {
                return TerraformSnapshot {
                    version: cli_version,
                    providers,
                    error: Some(format!("Provider {} HTTP {}", p.id, r.status().as_u16())),
                };
            }
            Err(err) => {
                return TerraformSnapshot {
                    version: cli_version,
                    providers,
                    error: Some(err.to_string()),
                };
            }
        }
    }

    TerraformSnapshot {
        version: cli_version,
        providers,
        error: None,
    }
}

async fn check_package(
    client: &Client,
    pkg: &PackageSource,
    existing: Option<&PackageSnapshot>,
    now: Timestamp,
) -> PackageSnapshot {
    let encoded = pkg.name.replace('/', "%2F");
    let url = format!("https://registry.npmjs.org/{encoded}");
    let data: Value = match client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => match r.json().await {
            Ok(v) => v,
            Err(err) => return pkg_error(&pkg.name, err.to_string()),
        },
        Ok(r) => return pkg_error(&pkg.name, format!("HTTP {}", r.status().as_u16())),
        Err(err) => return pkg_error(&pkg.name, err.to_string()),
    };

    let dist_tags = data.get("dist-tags").and_then(Value::as_object);
    let time_map = data.get("time").and_then(Value::as_object);
    let mut versions = BTreeMap::new();
    let mut quarantined = BTreeMap::new();

    for tag in &pkg.dist_tags {
        let Some(dist_ver) = dist_tags.and_then(|m| m.get(tag)).and_then(Value::as_str) else {
            continue;
        };
        let published_at = time_map
            .and_then(|m| m.get(dist_ver))
            .and_then(Value::as_str);

        if is_mature(published_at, now) {
            versions.insert(tag.clone(), dist_ver.to_owned());
        } else {
            quarantined.insert(
                tag.clone(),
                QuarantinedRelease {
                    version: dist_ver.to_owned(),
                    published_at: published_at
                        .map(str::to_owned)
                        .unwrap_or_else(|| now.to_string()),
                },
            );
            let mature = time_map
                .and_then(|m| find_newest_mature_npm(m, tag, dist_ver, now))
                .or_else(|| existing.and_then(|e| e.versions.get(tag).cloned()));
            if let Some(m) = mature {
                versions.insert(tag.clone(), m);
            }
        }
    }

    let pnpm_skills = if pkg.check_pnpm_skills {
        let target = versions.get("rc").or_else(|| versions.get("latest"));
        match target {
            Some(ver) => Some(detect_pnpm_native_skills(client, &pkg.name, ver).await),
            None => Some(Vec::new()),
        }
    } else {
        None
    };

    PackageSnapshot {
        name: pkg.name.clone(),
        pinned_unstable: Some(pkg.pinned_unstable),
        versions,
        quarantined,
        pnpm_skills,
        error: None,
    }
}

fn pkg_error(name: &str, err: String) -> PackageSnapshot {
    PackageSnapshot {
        name: name.to_owned(),
        pinned_unstable: None,
        versions: BTreeMap::new(),
        quarantined: BTreeMap::new(),
        pnpm_skills: None,
        error: Some(err),
    }
}

async fn detect_pnpm_native_skills(client: &Client, pkg_name: &str, version: &str) -> Vec<String> {
    let url =
        format!("https://data.jsdelivr.com/v1/packages/npm/{pkg_name}@{version}?structure=flat");
    let Ok(resp) = client.get(&url).send().await else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(data) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Ok(re) = Regex::new(r"(?i)^/skills/([^/]+)/SKILL\.md$") else {
        return Vec::new();
    };
    let mut found = BTreeSet::new();
    if let Some(files) = data.get("files").and_then(Value::as_array) {
        for f in files {
            if let Some(name) = f.get("name").and_then(Value::as_str)
                && let Some(caps) = re.captures(name)
                && let Some(skill) = caps.get(1)
            {
                found.insert(skill.as_str().to_owned());
            }
        }
    }
    found.into_iter().collect()
}

fn is_mature(published_at: Option<&str>, now: Timestamp) -> bool {
    let Some(raw) = published_at else {
        return true;
    };
    let Ok(ts) = raw.parse::<Timestamp>() else {
        return true;
    };
    now.as_second() - ts.as_second() >= MIN_RELEASE_AGE_SECS
}

fn find_newest_mature_npm(
    time_map: &serde_json::Map<String, Value>,
    tag: &str,
    target_ver: &str,
    now: Timestamp,
) -> Option<String> {
    let target_parsed = Version::parse(target_ver).ok();
    let mut candidates: Vec<(Version, String)> = Vec::new();

    for (ver, ts_val) in time_map {
        if ver == "created" || ver == "modified" {
            continue;
        }
        if !is_mature(ts_val.as_str(), now) {
            continue;
        }
        let Ok(parsed) = Version::parse(ver) else {
            continue;
        };
        if tag == "latest" && target_parsed.as_ref().is_some_and(|t| t.pre.is_empty()) {
            if !parsed.pre.is_empty() {
                continue;
            }
        } else if tag != "latest" {
            let pre = parsed.pre.as_str();
            if pre.is_empty()
                || (pre != tag
                    && !pre.starts_with(&format!("{tag}."))
                    && !pre.starts_with(&format!("{tag}-")))
            {
                continue;
            }
        }
        if let Some(ref target) = target_parsed
            && &parsed > target
        {
            continue;
        }
        candidates.push((parsed, ver.clone()));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, v)| v)
}

async fn check_crate(client: &Client, cr: &CrateSource, now: Timestamp) -> CrateSnapshot {
    let url = format!("https://crates.io/api/v1/crates/{}", cr.name);
    let data: Value = match client
        .get(&url)
        .header("Accept", "application/json")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => match r.json().await {
            Ok(v) => v,
            Err(err) => return crate_error(&cr.name, err.to_string()),
        },
        Ok(r) => return crate_error(&cr.name, format!("HTTP {}", r.status().as_u16())),
        Err(err) => return crate_error(&cr.name, err.to_string()),
    };

    let versions = data
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let stable_versions: Vec<&Value> = versions
        .iter()
        .filter(|v| {
            v.get("yanked").and_then(Value::as_bool) != Some(true)
                && v.get("num")
                    .and_then(Value::as_str)
                    .is_some_and(|n| !n.contains('-'))
        })
        .collect();

    let chosen = stable_versions
        .iter()
        .copied()
        .find(|v| is_mature(v.get("created_at").and_then(Value::as_str), now))
        .or_else(|| stable_versions.first().copied());

    let version = chosen
        .and_then(|v| v.get("num"))
        .and_then(Value::as_str)
        .or_else(|| {
            data.get("crate")
                .and_then(|c| c.get("max_stable_version").or_else(|| c.get("max_version")))
                .and_then(Value::as_str)
        })
        .map(str::to_owned);

    let Some(version) = version else {
        return crate_error(&cr.name, "No stable version found".to_owned());
    };

    let watched_features = cr.watch_feature_pattern.as_deref().and_then(|pat| {
        let re = Regex::new(pat).ok()?;
        let feats = chosen?.get("features")?.as_object()?;
        let mut matched: Vec<String> = feats.keys().filter(|k| re.is_match(k)).cloned().collect();
        matched.sort();
        Some(matched)
    });

    CrateSnapshot {
        name: cr.name.clone(),
        version: Some(version),
        watched_features,
        error: None,
    }
}

fn crate_error(name: &str, err: String) -> CrateSnapshot {
    CrateSnapshot {
        name: name.to_owned(),
        version: None,
        watched_features: None,
        error: Some(err),
    }
}

async fn check_doc(client: &Client, doc: &DocSource) -> DocSnapshot {
    let resp = match client.get(&doc.url).send().await {
        Ok(r) => r,
        Err(err) => {
            return DocSnapshot {
                id: doc.id.clone(),
                url: doc.url.clone(),
                status: None,
                last_updated: None,
                hash: None,
                error: Some(err.to_string()),
            };
        }
    };
    let status = resp.status().as_u16();
    if !resp.status().is_success() {
        return DocSnapshot {
            id: doc.id.clone(),
            url: doc.url.clone(),
            status: Some(status),
            last_updated: None,
            hash: None,
            error: Some(format!("HTTP {status}")),
        };
    }

    let raw = match resp.text().await {
        Ok(t) => t,
        Err(err) => {
            return DocSnapshot {
                id: doc.id.clone(),
                url: doc.url.clone(),
                status: Some(status),
                last_updated: None,
                hash: None,
                error: Some(err.to_string()),
            };
        }
    };

    let last_updated = Regex::new(r#"(?m)^lastUpdated:\s*["']?([^"'\n]+)["']?"#)
        .ok()
        .and_then(|re| re.captures(&raw))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_owned());

    let normalized = normalize_doc(&raw, &doc.kind);
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let hash: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();

    DocSnapshot {
        id: doc.id.clone(),
        url: doc.url.clone(),
        status: Some(status),
        last_updated,
        hash: Some(hash),
        error: None,
    }
}

fn normalize_doc(text: &str, kind: &str) -> String {
    if kind == "html" {
        let body = Regex::new(r"(?is)<main[^>]*>([\s\S]*?)</main>")
            .ok()
            .and_then(|re| re.captures(text))
            .and_then(|c| c.get(1))
            .map_or(text, |m| m.as_str());
        let no_script = Regex::new(r"(?is)<script[\s\S]*?</script>")
            .map(|re| re.replace_all(body, " ").into_owned())
            .unwrap_or_else(|_| body.to_owned());
        let no_style = Regex::new(r"(?is)<style[\s\S]*?</style>")
            .map(|re| re.replace_all(&no_script, " ").into_owned())
            .unwrap_or(no_script);
        let no_tags = Regex::new(r"<[^>]+>")
            .map(|re| re.replace_all(&no_style, " ").into_owned())
            .unwrap_or(no_style);
        no_tags.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text.replace("\r\n", "\n")
            .lines()
            .filter(|l| !l.starts_with("Generated at:"))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned()
    }
}

async fn check_skill_repo(client: &Client, repo: &SkillRepoSource) -> Option<SkillRepoSnapshot> {
    let gh_repo = repo.github_repo.as_deref()?;
    let url = format!("https://api.github.com/repos/{gh_repo}/commits?per_page=1");
    let mut req = client
        .get(&url)
        .header("Accept", "application/vnd.github+json");
    if let Ok(token) = env::var("GITHUB_TOKEN")
        && !token.is_empty()
    {
        req = req.bearer_auth(token);
    }

    let commits: Vec<Value> = match req.send().await {
        Ok(r) if r.status().is_success() => match r.json().await {
            Ok(v) => v,
            Err(err) => {
                return Some(SkillRepoSnapshot {
                    id: repo.id.clone(),
                    github_repo: gh_repo.to_owned(),
                    head_sha: None,
                    committed_at: None,
                    error: Some(err.to_string()),
                });
            }
        },
        Ok(r) => {
            return Some(SkillRepoSnapshot {
                id: repo.id.clone(),
                github_repo: gh_repo.to_owned(),
                head_sha: None,
                committed_at: None,
                error: Some(format!("HTTP {}", r.status().as_u16())),
            });
        }
        Err(err) => {
            return Some(SkillRepoSnapshot {
                id: repo.id.clone(),
                github_repo: gh_repo.to_owned(),
                head_sha: None,
                committed_at: None,
                error: Some(err.to_string()),
            });
        }
    };

    let Some(latest) = commits.first() else {
        return Some(SkillRepoSnapshot {
            id: repo.id.clone(),
            github_repo: gh_repo.to_owned(),
            head_sha: None,
            committed_at: None,
            error: Some("No commits returned".to_owned()),
        });
    };

    let sha = latest
        .get("sha")
        .and_then(Value::as_str)
        .map(|s| s.chars().take(12).collect::<String>());
    let committed_at = latest
        .get("commit")
        .and_then(|c| c.get("committer"))
        .and_then(|c| c.get("date"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    Some(SkillRepoSnapshot {
        id: repo.id.clone(),
        github_repo: gh_repo.to_owned(),
        head_sha: sha,
        committed_at,
        error: None,
    })
}

fn diff_snapshots(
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

fn format_diff_markdown(diff: &DriftReport) -> String {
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

    let sections: [(&str, &[String]); 7] = [
        ("Runtime & Toolchain Releases", &{
            let mut v = Vec::new();
            v.extend(diff.changes.node_lts.clone());
            v.extend(diff.changes.rust_stable.clone());
            v.extend(diff.changes.terraform.clone());
            v
        }),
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
