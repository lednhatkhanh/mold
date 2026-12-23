//! Registry and runtime release fetchers (Node LTS, Rust stable, Terraform, npm, crates.io).

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use regex::Regex;
use reqwest::Client;
use semver::Version;
use serde_json::Value;

use super::MIN_RELEASE_AGE_SECS;
use super::types::{
    CrateSnapshot, CrateSource, NodeLtsSnapshot, PackageSnapshot, PackageSource,
    QuarantinedRelease, RustStableSnapshot, TerraformSnapshot, TerraformSource,
};

pub(super) async fn check_node_lts(client: &Client, url: &str) -> NodeLtsSnapshot {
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

pub(super) async fn check_rust_stable(client: &Client, url: &str) -> RustStableSnapshot {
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

pub(super) async fn check_terraform(client: &Client, tf: &TerraformSource) -> TerraformSnapshot {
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

pub(super) async fn check_package(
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

pub(super) fn is_mature(published_at: Option<&str>, now: Timestamp) -> bool {
    let Some(raw) = published_at else {
        return true;
    };
    let Ok(ts) = raw.parse::<Timestamp>() else {
        return true;
    };
    now.as_second() - ts.as_second() >= MIN_RELEASE_AGE_SECS
}

pub(super) fn find_newest_mature_npm(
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

pub(super) async fn check_crate(
    client: &Client,
    cr: &CrateSource,
    now: Timestamp,
) -> CrateSnapshot {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maturity_quarantine_enforces_24_hour_window() {
        let now: Timestamp = "2026-12-24T12:00:00Z".parse().expect("now");
        assert!(is_mature(Some("2026-12-23T12:00:00Z"), now));
        assert!(is_mature(Some("2026-12-22T00:00:00Z"), now));
        assert!(!is_mature(Some("2026-12-23T12:00:01Z"), now));
        assert!(!is_mature(Some("2026-12-24T11:30:00Z"), now));
    }

    #[test]
    fn find_newest_mature_npm_filters_quarantined_and_prereleases() {
        let now: Timestamp = "2026-12-24T12:00:00Z".parse().expect("now");
        let time_map = json!({
            "created": "2024-01-01T00:00:00Z",
            "1.0.0": "2026-12-20T00:00:00Z",
            "1.1.0": "2026-12-22T00:00:00Z",
            "1.2.0-rc.1": "2026-12-22T00:00:00Z",
            "1.2.0-rc.2": "2026-12-24T11:00:00Z",
            "1.2.0": "2026-12-24T11:00:00Z"
        })
        .as_object()
        .expect("object")
        .clone();

        // For `latest` targeting 1.2.0 (quarantined), newest mature stable is 1.1.0 (not 1.2.0-rc.1)
        assert_eq!(
            find_newest_mature_npm(&time_map, "latest", "1.2.0", now).as_deref(),
            Some("1.1.0")
        );

        // For `rc` targeting 1.2.0-rc.2 (quarantined), newest mature rc is 1.2.0-rc.1
        assert_eq!(
            find_newest_mature_npm(&time_map, "rc", "1.2.0-rc.2", now).as_deref(),
            Some("1.2.0-rc.1")
        );
    }
}
