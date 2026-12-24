//! Next.js / TypeScript repository audit checks.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde_json::Value;

use super::{AuditFinding, AuditSeverity, read_json, rel_str, walk_files};

const REQUIRED_TS_FLAGS: &[&str] = &[
    "strict",
    "noUncheckedIndexedAccess",
    "exactOptionalPropertyTypes",
    "verbatimModuleSyntax",
    "erasableSyntaxOnly",
    "noImplicitOverride",
    "noImplicitReturns",
    "noFallthroughCasesInSwitch",
    "noPropertyAccessFromIndexSignature",
    "useUnknownInCatchVariables",
    "isolatedModules",
    "noUncheckedSideEffectImports",
];

pub(super) fn audit_nextjs(project_root: &Path, findings: &mut Vec<AuditFinding>) {
    let app_root = if project_root.join("apps/web/package.json").is_file() {
        project_root.join("apps/web")
    } else {
        project_root.to_path_buf()
    };

    let root_pkg = read_json(&project_root.join("package.json"));
    let app_pkg = if app_root == project_root {
        root_pkg.clone()
    } else {
        read_json(&app_root.join("package.json"))
    };

    match &root_pkg {
        None => findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "toolchain".to_owned(),
            message: "Missing root package.json.".to_owned(),
            file: None,
        }),
        Some(pkg) => {
            if pkg.get("type").and_then(Value::as_str) != Some("module") {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: r#"Root package.json must set "type": "module" (ESM-only)."#
                        .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
            if !pkg
                .get("packageManager")
                .and_then(Value::as_str)
                .is_some_and(|pm| pm.starts_with("pnpm@12."))
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: r#"Root package.json should declare "packageManager": "pnpm@12.x"."#
                        .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
            let has_turbo = pkg
                .get("dependencies")
                .and_then(|d| d.get("turbo"))
                .is_some()
                || pkg
                    .get("devDependencies")
                    .and_then(|d| d.get("turbo"))
                    .is_some();
            if has_turbo {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "monorepo".to_owned(),
                    message:
                        r#"Remove legacy "turbo" dependency; Mold uses Moon (`@moonrepo/cli`)."#
                            .to_owned(),
                    file: Some("package.json".to_owned()),
                });
            }
        }
    }

    if let Some(pkg) = &app_pkg {
        let app_pkg_rel = rel_str(project_root, &app_root.join("package.json"));
        if pkg
            .get("imports")
            .and_then(|i| i.get("#/*"))
            .and_then(Value::as_str)
            != Some("./src/*")
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "toolchain".to_owned(),
                message: r##"App package.json should declare "imports": { "#/*": "./src/*" }."##
                    .to_owned(),
                file: Some(app_pkg_rel.clone()),
            });
        }

        let mut all_deps: BTreeMap<String, String> = BTreeMap::new();
        for section in ["dependencies", "devDependencies"] {
            if let Some(obj) = pkg.get(section).and_then(Value::as_object) {
                for (k, v) in obj {
                    if let Some(spec) = v.as_str() {
                        all_deps.insert(k.clone(), spec.to_owned());
                    }
                }
            }
        }

        let unstable_re = Regex::new(r"^[\^~](0\.|.*-)").ok();
        for (dep, spec) in &all_deps {
            if dep == "openapi-typescript" || dep == "openapi-fetch" {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "dependencies".to_owned(),
                    message: format!(
                        "`{dep}` is in maintenance mode and incompatible with TypeScript 7. Migrate `packages/contracts/` to `orval` (`mold add contracts --force`)."
                    ),
                    file: Some(app_pkg_rel.clone()),
                });
            }
            if spec != "catalog:" && unstable_re.as_ref().is_some_and(|re| re.is_match(spec)) {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "dependencies".to_owned(),
                    message: format!(
                        r#"Unstable package "{dep}": "{spec}" must be exact-pinned (no ^ or ~)."#
                    ),
                    file: Some(app_pkg_rel.clone()),
                });
            }
        }
    }

    // pnpm-workspace.yaml
    let ws_yaml = project_root.join("pnpm-workspace.yaml");
    match fs::read_to_string(&ws_yaml) {
        Err(_) => findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "toolchain".to_owned(),
            message: "Missing pnpm-workspace.yaml (catalog, minimumReleaseAge, allowBuilds)."
                .to_owned(),
            file: None,
        }),
        Ok(yaml) => {
            if !yaml.contains("minimumReleaseAge:") && !yaml.contains("minimumReleaseAge :") {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "toolchain".to_owned(),
                    message: "pnpm-workspace.yaml is missing minimumReleaseAge supply-chain guard."
                        .to_owned(),
                    file: Some("pnpm-workspace.yaml".to_owned()),
                });
            }
            if let Ok(re) = Regex::new(r"skills:\s*\n\s*dirs:\s*\n\s*-\s+")
                && re.is_match(&yaml)
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Hygiene,
                    category: "toolchain".to_owned(),
                    message: "Remove non-empty skills.dirs from project pnpm-workspace.yaml (pnpm 12 requires skills.dirs in global config.yaml).".to_owned(),
                    file: Some("pnpm-workspace.yaml".to_owned()),
                });
            }
            if yaml.contains("openapi-typescript:")
                || yaml.contains("\"openapi-typescript\":")
                || yaml.contains("openapi-fetch:")
                || yaml.contains("\"openapi-fetch\":")
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "dependencies".to_owned(),
                    message: "`openapi-typescript` / `openapi-fetch` are in maintenance mode and incompatible with TypeScript 7. Migrate `packages/contracts/` to `orval` (`mold add contracts --force`).".to_owned(),
                    file: Some("pnpm-workspace.yaml".to_owned()),
                });
            }
            if let Ok(cat_re) = Regex::new(
                r#"^\s*["']?([@\w/-]+)["']?\s*:\s*["']?([\^~](?:0\.\d+|[^"'\s]+-[^"'\s]+))["']?"#,
            ) {
                for line in yaml.lines() {
                    if let Some(caps) = cat_re.captures(line)
                        && let (Some(name), Some(spec)) = (caps.get(1), caps.get(2))
                    {
                        findings.push(AuditFinding {
                            severity: AuditSeverity::Recommended,
                            category: "dependencies".to_owned(),
                            message: format!(
                                r#"Catalog entry "{}": "{}" is 0.x/prerelease and must be exact-pinned."#,
                                name.as_str(),
                                spec.as_str()
                            ),
                            file: Some("pnpm-workspace.yaml".to_owned()),
                        });
                    }
                }
            }
        }
    }

    // tsconfig.json
    let tsconfig_path = app_root.join("tsconfig.json");
    let tsconfig_rel = rel_str(project_root, &tsconfig_path);
    match read_json(&tsconfig_path).and_then(|v| v.get("compilerOptions").cloned()) {
        None => findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "typescript".to_owned(),
            message: "Missing or invalid tsconfig.json.".to_owned(),
            file: Some(tsconfig_rel),
        }),
        Some(opts) => {
            if opts.get("baseUrl").is_some() {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "typescript".to_owned(),
                    message: r##"Remove "baseUrl" from tsconfig.json; use package.json "#/*" imports instead."##.to_owned(),
                    file: Some(tsconfig_rel.clone()),
                });
            }
            for flag in REQUIRED_TS_FLAGS {
                if opts.get(*flag).and_then(Value::as_bool) != Some(true) {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Recommended,
                        category: "typescript".to_owned(),
                        message: format!(r#"Missing strict TypeScript flag "{flag}: true"."#),
                        file: Some(tsconfig_rel.clone()),
                    });
                }
            }
            let has_ts_ext = opts
                .get("allowImportingTsExtensions")
                .and_then(Value::as_bool)
                == Some(true)
                || opts
                    .get("rewriteRelativeImportExtensions")
                    .and_then(Value::as_bool)
                    == Some(true);
            if !has_ts_ext {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "typescript".to_owned(),
                    message: "Enable allowImportingTsExtensions (apps) or rewriteRelativeImportExtensions (libs).".to_owned(),
                    file: Some(tsconfig_rel),
                });
            }
        }
    }

    // next.config.ts
    let next_config_path = app_root.join("next.config.ts");
    let mut has_cache_components = false;
    match fs::read_to_string(&next_config_path) {
        Err(_) => findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "nextjs".to_owned(),
            message: "Missing next.config.ts.".to_owned(),
            file: None,
        }),
        Ok(next_cfg) => {
            let next_rel = rel_str(project_root, &next_config_path);
            if let Ok(re) = Regex::new(r"reactCompiler\s*:\s*true")
                && !re.is_match(&next_cfg)
            {
                findings.push(AuditFinding {
                    severity: AuditSeverity::Recommended,
                    category: "nextjs".to_owned(),
                    message: "next.config.ts should enable reactCompiler: true.".to_owned(),
                    file: Some(next_rel.clone()),
                });
            }
            if let Ok(re) = Regex::new(r"cacheComponents\s*:\s*true") {
                has_cache_components = re.is_match(&next_cfg);
                if !has_cache_components {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Recommended,
                        category: "nextjs".to_owned(),
                        message: "next.config.ts should enable cacheComponents: true (with partialPrefetching: true).".to_owned(),
                        file: Some(next_rel),
                    });
                }
            }
        }
    }

    if !project_root.join(".oxlintrc.json").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "lint".to_owned(),
            message: "Missing .oxlintrc.json.".to_owned(),
            file: None,
        });
    } else if let Some(oxlint) = read_json(&project_root.join(".oxlintrc.json")) {
        let rules = oxlint.get("rules").and_then(Value::as_object);
        let required_any_rules = [
            "typescript/no-explicit-any",
            "typescript/no-unsafe-argument",
            "typescript/no-unsafe-assignment",
            "typescript/no-unsafe-call",
            "typescript/no-unsafe-member-access",
            "typescript/no-unsafe-return",
        ];
        let missing: Vec<&str> = required_any_rules
            .into_iter()
            .filter(|rule| {
                let Some(val) = rules.and_then(|r| r.get(*rule)) else {
                    return true;
                };
                match val {
                    Value::String(s) => s == "off",
                    Value::Array(arr) => arr.first().and_then(Value::as_str) == Some("off"),
                    _ => false,
                }
            })
            .collect();
        if !missing.is_empty() {
            findings.push(AuditFinding {
                severity: AuditSeverity::Recommended,
                category: "lint".to_owned(),
                message: format!(
                    "Enable TypeScript `any` guardrails in .oxlintrc.json (missing or off: {}).",
                    missing.join(", ")
                ),
                file: Some(".oxlintrc.json".to_owned()),
            });
        }
    }
    if !project_root.join("oxfmt.config.ts").is_file() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Recommended,
            category: "format".to_owned(),
            message: "Missing oxfmt.config.ts.".to_owned(),
            file: None,
        });
    }

    let vitest_path = app_root.join("vitest.config.ts");
    if let Ok(vitest_raw) = fs::read_to_string(&vitest_path)
        && let Ok(re) = Regex::new(r"restoreMocks\s*:\s*true")
        && !re.is_match(&vitest_raw)
    {
        findings.push(AuditFinding {
            severity: AuditSeverity::Hygiene,
            category: "testing".to_owned(),
            message: "vitest.config.ts should set `restoreMocks: true` so spies/mocks never leak across tests (https://vitest.dev/guide/learn/writing-tests-with-ai).".to_owned(),
            file: Some(rel_str(project_root, &vitest_path)),
        });
    }

    let pw_path = app_root.join("playwright.config.ts");
    if let Ok(pw_raw) = fs::read_to_string(&pw_path)
        && let (Ok(block_c), Ok(line_c), Ok(dev_re)) = (
            Regex::new(r"/\*[\s\S]*?\*/"),
            Regex::new(r"(?m)//.*$"),
            Regex::new(r"next\s+dev"),
        )
    {
        let without_blocks = block_c.replace_all(&pw_raw, "");
        let stripped = line_c.replace_all(&without_blocks, "");
        if dev_re.is_match(&stripped) {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "testing".to_owned(),
                message: "playwright.config.ts runs against `next dev`. Always run E2E against `next build && next start`.".to_owned(),
                file: Some(rel_str(project_root, &pw_path)),
            });
        }
    }

    // Source scan (src/**)
    let src_dir = app_root.join("src");
    if !src_dir.is_dir() {
        findings.push(AuditFinding {
            severity: AuditSeverity::Critical,
            category: "architecture".to_owned(),
            message: "Missing mandatory src/ directory.".to_owned(),
            file: Some(rel_str(project_root, &app_root)),
        });
        return;
    }

    let server_only_re = Regex::new(r#"(?m)^import\s+["']server-only["'];?"#).ok();
    let feature_path_re = Regex::new(r"^features/([^/]+)/").ok();
    let cross_feature_re = Regex::new(r#"from\s+["']#/features/([^/"']+)/"#).ok();
    let manual_memo_re = Regex::new(r"\b(useMemo|useCallback|React\.memo)\s*\(").ok();
    let memo_comment_re = Regex::new(r"(?i)//\s*memo:").ok();
    let force_dynamic_re =
        Regex::new(r#"(?m)^\s*export\s+const\s+dynamic\s*=\s*["']force-dynamic["']"#).ok();

    for file in walk_files(&src_dir) {
        let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if ext != "ts" && ext != "tsx" {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let rel = rel_str(project_root, &file);
        let rel_src = rel_str(&src_dir, &file);

        let is_server_file = (rel_src.starts_with("server/")
            || (rel_src.starts_with("features/") && rel_src.contains("/server/")))
            && !rel_src.ends_with(".test.ts")
            && !rel_src.ends_with(".test.tsx");
        if is_server_file
            && server_only_re
                .as_ref()
                .is_some_and(|re| !re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "security".to_owned(),
                message: r#"Server module is missing `import "server-only";`."#.to_owned(),
                file: Some(rel.clone()),
            });
        }

        if let Some(own_feature) = feature_path_re
            .as_ref()
            .and_then(|re| re.captures(&rel_src))
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
            && let Some(re) = &cross_feature_re
        {
            for caps in re.captures_iter(&content) {
                if let Some(target_feature) = caps.get(1).map(|m| m.as_str())
                    && target_feature != own_feature
                {
                    findings.push(AuditFinding {
                        severity: AuditSeverity::Critical,
                        category: "architecture".to_owned(),
                        message: format!(
                            r#"Cross-feature deep import from feature "{own_feature}" into "{target_feature}". Move shared code to src/domain/, src/lib/, or src/components/ui/."#
                        ),
                        file: Some(rel.clone()),
                    });
                }
            }
        }

        if manual_memo_re
            .as_ref()
            .is_some_and(|re| re.is_match(&content))
            && memo_comment_re
                .as_ref()
                .is_some_and(|re| !re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "react-compiler".to_owned(),
                message: "Manual useMemo/useCallback/React.memo detected without justifying comment (`// memo: <reason>`). Let React Compiler own memoization.".to_owned(),
                file: Some(rel.clone()),
            });
        }

        if has_cache_components
            && rel_src.starts_with("app/")
            && force_dynamic_re
                .as_ref()
                .is_some_and(|re| re.is_match(&content))
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Critical,
                category: "nextjs".to_owned(),
                message: r#"`export const dynamic = "force-dynamic"` is incompatible with `cacheComponents: true`. Remove it and wrap request-time reads (`cookies()`, `headers()`, `getSession()`, `searchParams`) in `<Suspense>`."#.to_owned(),
                file: Some(rel.clone()),
            });
        }

        if (rel_src == "index.ts" || rel_src.ends_with("/index.ts"))
            && rel_src != "lib/hooks/index.ts"
            && rel_src != "server/db/index.ts"
        {
            findings.push(AuditFinding {
                severity: AuditSeverity::Hygiene,
                category: "architecture".to_owned(),
                message: "Avoid generic index.ts barrel files (only curated facades like src/lib/hooks/index.ts are allowed).".to_owned(),
                file: Some(rel),
            });
        }
    }
}
