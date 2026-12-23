//! Documentation URL hashing and official skill repository commit trackers.

use std::env;

use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::types::{DocSnapshot, DocSource, SkillRepoSnapshot, SkillRepoSource};

pub(super) async fn check_doc(client: &Client, doc: &DocSource) -> DocSnapshot {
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

    let last_updated = extract_last_updated(&raw);
    let normalized = normalize_doc(&raw, &doc.kind);
    let hash = short_sha256(&normalized);

    DocSnapshot {
        id: doc.id.clone(),
        url: doc.url.clone(),
        status: Some(status),
        last_updated,
        hash: Some(hash),
        error: None,
    }
}

pub(super) fn extract_last_updated(raw: &str) -> Option<String> {
    Regex::new(r#"(?m)^lastUpdated:\s*["']?([^"'\n]+)["']?"#)
        .ok()
        .and_then(|re| re.captures(raw))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_owned())
}

pub(super) fn short_sha256(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub(super) fn normalize_doc(text: &str, kind: &str) -> String {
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

pub(super) async fn check_skill_repo(
    client: &Client,
    repo: &SkillRepoSource,
) -> Option<SkillRepoSnapshot> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_doc_and_last_updated_are_deterministic() {
        let md = "---\nlastUpdated: \"2026-12-15\"\n---\r\nGenerated at: 2026-12-24\r\n# Hello\r\nBody\r\n";
        assert_eq!(extract_last_updated(md).as_deref(), Some("2026-12-15"));
        let norm = normalize_doc(md, "markdown");
        assert!(!norm.contains("Generated at:"));
        assert_eq!(short_sha256(&norm).len(), 16);

        let html = "<html><head><style>.x{}</style></head><body><nav>skip</nav><main><h1>Title</h1><script>var a=1;</script><p>Hi   there</p></main></body></html>";
        assert_eq!(normalize_doc(html, "html"), "Title Hi there");
    }
}
