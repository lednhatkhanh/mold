//! Antigravity-native global and workspace skill scanner (`mold check-skills`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::cli::CheckSkillsArgs;
use crate::paths::home_dir;

/// A single discovered skill location.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLocation {
    /// Logical source origin (e.g. `gemini-config-skills`, `plugin:vercel-plugin`).
    pub origin: String,
    /// Full filesystem path to the skill directory.
    pub path: String,
}

/// A global skill and all locations where it was discovered.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillEntry {
    /// Skill directory name.
    pub name: String,
    /// Every location where this skill exists.
    pub locations: Vec<SkillLocation>,
}

/// A workspace-scoped project skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSkillEntry {
    /// Skill directory name.
    pub name: String,
    /// Full filesystem path to the project skill directory.
    pub path: String,
}

/// A project skill that duplicates an already-installed global skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverlap {
    /// Skill directory name.
    pub name: String,
    /// Project skill path.
    pub project_path: String,
    /// Global locations providing the same skill.
    pub global_locations: Vec<SkillLocation>,
}

/// Full Antigravity skill scan report.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanReport {
    /// Number of unique global skills discovered.
    pub global_skill_count: usize,
    /// All global skills sorted alphabetically.
    pub global_skills: Vec<SkillEntry>,
    /// Global skills installed in more than one location.
    pub global_duplicates: Vec<SkillEntry>,
    /// Workspace project skills discovered.
    pub project_skills: Vec<ProjectSkillEntry>,
    /// Project skills overlapping global skills.
    pub project_overlaps_global: Vec<ProjectOverlap>,
}

#[derive(Debug, Deserialize)]
struct CustomizationsJson {
    #[serde(default)]
    entries: Vec<CustomizationEntry>,
}

#[derive(Debug, Deserialize)]
struct CustomizationEntry {
    path: Option<String>,
}

#[derive(Debug)]
struct SkillSource {
    origin: String,
    dir: PathBuf,
}

/// Runs `mold check-skills`.
///
/// # Errors
///
/// Returns an error if JSON serialization fails.
pub fn run(args: &CheckSkillsArgs) -> Result<()> {
    let report = scan_skills(args.project.as_deref(), args.include_self);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("{}", format_markdown(&report));
    }
    Ok(())
}

/// Scans Antigravity global (`~/.gemini/config/`) and optional workspace (`.agents/`) skills.
#[must_use]
pub fn scan_skills(project_path: Option<&Path>, include_self: bool) -> SkillScanReport {
    scan_skills_in(home_dir().as_deref(), project_path, include_self)
}

/// Scans Antigravity global and optional workspace skills using an explicit `home` directory.
#[must_use]
pub(crate) fn scan_skills_in(
    home: Option<&Path>,
    project_path: Option<&Path>,
    include_self: bool,
) -> SkillScanReport {
    let mut sources: Vec<SkillSource> = Vec::new();

    if let Some(home) = home {
        let gemini_cfg = home.join(".gemini").join("config");
        sources.push(SkillSource {
            origin: "gemini-config-skills".to_owned(),
            dir: gemini_cfg.join("skills"),
        });

        // Antigravity global declared skills.json
        for dir in read_declared_dirs(&gemini_cfg.join("skills.json"), &gemini_cfg, home) {
            sources.push(SkillSource {
                origin: "gemini-config-skills-json".to_owned(),
                dir,
            });
        }

        // Antigravity global plugins/*/skills
        let plugins_dir = gemini_cfg.join("plugins");
        collect_plugin_skill_sources(&plugins_dir, include_self, &mut sources);

        // Antigravity global declared plugins.json
        for dir in read_declared_dirs(&gemini_cfg.join("plugins.json"), &gemini_cfg, home) {
            collect_plugin_skill_sources(&dir, include_self, &mut sources);
        }
    }

    let mut global_map: BTreeMap<String, Vec<SkillLocation>> = BTreeMap::new();
    let mut seen_paths: BTreeSet<(String, PathBuf)> = BTreeSet::new();

    for source in sources {
        for name in list_dir_entries(&source.dir) {
            let full = source.dir.join(&name);
            let canonical = fs::canonicalize(&full).unwrap_or_else(|_| full.clone());
            if !seen_paths.insert((name.clone(), canonical)) {
                continue;
            }
            global_map.entry(name).or_default().push(SkillLocation {
                origin: source.origin.clone(),
                path: full.display().to_string(),
            });
        }
    }

    let global_skills: Vec<SkillEntry> = global_map
        .iter()
        .map(|(name, locations)| SkillEntry {
            name: name.clone(),
            locations: locations.clone(),
        })
        .collect();

    let global_duplicates: Vec<SkillEntry> = global_skills
        .iter()
        .filter(|entry| entry.locations.len() > 1)
        .cloned()
        .collect();

    let mut project_skills: Vec<ProjectSkillEntry> = Vec::new();
    let mut project_overlaps_global: Vec<ProjectOverlap> = Vec::new();

    if let Some(project) = project_path {
        let abs_project = fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        let project_dirs = list_workspace_skill_dirs(&abs_project, home);
        let mut seen = BTreeSet::new();

        for dir in project_dirs {
            for name in list_dir_entries(&dir) {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let path = dir.join(&name).display().to_string();
                project_skills.push(ProjectSkillEntry { name, path });
            }
        }
        project_skills.sort_by(|a, b| a.name.cmp(&b.name));

        for skill in &project_skills {
            if let Some(global_locations) = global_map.get(&skill.name) {
                project_overlaps_global.push(ProjectOverlap {
                    name: skill.name.clone(),
                    project_path: skill.path.clone(),
                    global_locations: global_locations.clone(),
                });
            }
        }
    }

    SkillScanReport {
        global_skill_count: global_skills.len(),
        global_skills,
        global_duplicates,
        project_skills,
        project_overlaps_global,
    }
}

fn collect_plugin_skill_sources(
    plugins_dir: &Path,
    include_self: bool,
    out: &mut Vec<SkillSource>,
) {
    let Ok(entries) = fs::read_dir(plugins_dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if ft.is_dir() || ft.is_symlink() {
                entry.file_name().into_string().ok()
            } else {
                None
            }
        })
        .collect();
    names.sort();

    for plugin_name in names {
        if !include_self && plugin_name == "mold" {
            continue;
        }
        out.push(SkillSource {
            origin: format!("plugin:{plugin_name}"),
            dir: plugins_dir.join(&plugin_name).join("skills"),
        });
    }
}

fn list_workspace_skill_dirs(project_root: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let agents_dir = project_root.join(".agents");
    let mut dirs = vec![agents_dir.join("skills")];

    if let Some(home) = home {
        dirs.extend(read_declared_dirs(
            &agents_dir.join("skills.json"),
            project_root,
            home,
        ));
    }

    let workspace_plugins = agents_dir.join("plugins");
    for plugin in list_dir_entries(&workspace_plugins) {
        dirs.push(workspace_plugins.join(plugin).join("skills"));
    }

    let mut unique = Vec::new();
    let mut seen = BTreeSet::new();
    for dir in dirs {
        if seen.insert(dir.clone()) {
            unique.push(dir);
        }
    }
    unique
}

fn read_declared_dirs(json_path: &Path, base_dir: &Path, home: &Path) -> Vec<PathBuf> {
    let Ok(raw) = fs::read_to_string(json_path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<CustomizationsJson>(&raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in parsed.entries {
        let Some(p) = entry.path else { continue };
        if p.is_empty() {
            continue;
        }
        if let Some(rest) = p.strip_prefix("~/") {
            out.push(home.join(rest));
        } else if Path::new(&p).is_absolute() {
            out.push(PathBuf::from(p));
        } else {
            out.push(base_dir.join(p));
        }
    }
    out
}

fn list_dir_entries(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if ft.is_dir() || ft.is_symlink() {
                entry.file_name().into_string().ok()
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

fn format_markdown(report: &SkillScanReport) -> String {
    let mut lines = vec![
        "# Antigravity Global & Project Skills Audit".to_owned(),
        String::new(),
        format!(
            "- **Global skills discovered:** {}",
            report.global_skill_count
        ),
        format!(
            "- **Global duplicates:** {}",
            report.global_duplicates.len()
        ),
    ];

    if !report.project_skills.is_empty() || !report.project_overlaps_global.is_empty() {
        lines.push(format!(
            "- **Project skills:** {}",
            report.project_skills.len()
        ));
        lines.push(format!(
            "- **Project skills overlapping global:** {}",
            report.project_overlaps_global.len()
        ));
    }
    lines.push(String::new());

    if !report.global_duplicates.is_empty() {
        lines.push("## Duplicate Global Skills".to_owned());
        for dup in &report.global_duplicates {
            let locs = dup
                .locations
                .iter()
                .map(|l| format!("`{}`", l.path))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!("- **{}**: {locs}", dup.name));
        }
        lines.push(String::new());
    }

    if !report.project_overlaps_global.is_empty() {
        lines.push("## Project Skills Already Installed Globally (Remove from Project)".to_owned());
        for overlap in &report.project_overlaps_global {
            let locs = overlap
                .global_locations
                .iter()
                .map(|l| format!("`{}`", l.origin))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!(
                "- **{}** (project: `{}`, global: {locs})",
                overlap.name, overlap.project_path
            ));
        }
        lines.push(String::new());
    }

    lines.push("## Installed Global Skills".to_owned());
    for skill in &report.global_skills {
        let origins = skill
            .locations
            .iter()
            .map(|l| l.origin.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("- `{}` ({origins})", skill.name));
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scans_global_plugins_declared_dirs_duplicates_and_project_overlaps() {
        let tmp = TempDir::new().expect("tempdir");
        let home = tmp.path().join("home");
        let project = tmp.path().join("repo");
        let gemini = home.join(".gemini/config");

        // Global skills
        fs::create_dir_all(gemini.join("skills/postgres")).expect("postgres");
        fs::create_dir_all(gemini.join("skills/shared-dup")).expect("dup1");

        // Extra declared skills.json using ~/ path
        fs::create_dir_all(home.join("extra-skills/shared-dup")).expect("dup2");
        fs::create_dir_all(home.join("extra-skills/custom-global")).expect("custom");
        fs::write(
            gemini.join("skills.json"),
            r#"{"entries":[{"path":"~/extra-skills"}]}"#,
        )
        .expect("skills.json");

        // Plugin skills: another plugin + mold itself
        fs::create_dir_all(gemini.join("plugins/vercel/skills/ai-sdk")).expect("vercel");
        fs::create_dir_all(gemini.join("plugins/mold/skills/mold-init")).expect("mold");

        // Workspace project skills: one overlapping global, one project-only
        fs::create_dir_all(project.join(".agents/skills/postgres")).expect("proj overlap");
        fs::create_dir_all(project.join(".agents/skills/react-aria")).expect("proj unique");

        // include_self = false excludes plugin:mold
        let report = scan_skills_in(Some(&home), Some(&project), false);
        let global_names: Vec<&str> = report
            .global_skills
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert!(global_names.contains(&"postgres"));
        assert!(global_names.contains(&"custom-global"));
        assert!(global_names.contains(&"ai-sdk"));
        assert!(!global_names.contains(&"mold-init"));

        // Duplicate global skill detected
        assert_eq!(report.global_duplicates.len(), 1);
        assert_eq!(report.global_duplicates[0].name, "shared-dup");

        // Project skill path is correctly rooted and overlap detected
        assert_eq!(report.project_skills.len(), 2);
        let react_aria = report
            .project_skills
            .iter()
            .find(|s| s.name == "react-aria")
            .expect("react-aria");
        assert!(
            react_aria.path.ends_with(".agents/skills/react-aria"),
            "unexpected project skill path: {}",
            react_aria.path
        );
        assert_eq!(report.project_overlaps_global.len(), 1);
        assert_eq!(report.project_overlaps_global[0].name, "postgres");

        // include_self = true includes plugin:mold
        let with_self = scan_skills_in(Some(&home), None, true);
        assert!(
            with_self
                .global_skills
                .iter()
                .any(|s| s.name == "mold-init")
        );
    }
}
