//! Data models for `sources.json`, `baseline.json`, `.mold-local.json`, and drift reports.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SourcesFile {
    pub node_lts_url: String,
    pub rust_channel_url: Option<String>,
    pub terraform: Option<TerraformSource>,
    pub packages: Vec<PackageSource>,
    #[serde(default)]
    pub crates: Vec<CrateSource>,
    pub docs: Vec<DocSource>,
    #[serde(default)]
    pub skill_repos: Vec<SkillRepoSource>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PackageSource {
    pub name: String,
    pub dist_tags: Vec<String>,
    pub pinned_unstable: bool,
    pub check_pnpm_skills: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CrateSource {
    pub name: String,
    pub watch_feature_pattern: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TerraformSource {
    pub checkpoint_url: String,
    pub providers: Vec<TerraformProviderSource>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct TerraformProviderSource {
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct DocSource {
    pub id: String,
    pub url: String,
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SkillRepoSource {
    pub id: String,
    pub github_repo: Option<String>,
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
    /// Rust version (e.g. `1.101.0`).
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
pub(super) struct LocalSkillsState {
    pub generated_at: String,
    pub names: Vec<String>,
    pub duplicates: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DriftReport {
    pub has_drift: bool,
    pub baseline_generated_at: Option<String>,
    pub checked_at: String,
    pub changes: DiffChanges,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DiffChanges {
    pub node_lts: Vec<String>,
    pub rust_stable: Vec<String>,
    pub terraform: Vec<String>,
    pub packages: Vec<String>,
    pub crates: Vec<String>,
    pub docs: Vec<String>,
    pub skill_repos: Vec<String>,
    pub global_skills: Vec<String>,
    pub quarantined: Vec<String>,
    pub errors: Vec<String>,
}
