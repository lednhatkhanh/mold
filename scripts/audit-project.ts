import { existsSync, realpathSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { scanSkills } from "./check-global-skills.ts";

export type AuditSeverity = "critical" | "recommended" | "hygiene";

export type AuditFinding = {
  readonly severity: AuditSeverity;
  readonly category: string;
  readonly message: string;
  readonly file?: string;
};

export type AuditReport = {
  readonly projectRoot: string;
  readonly counts: Record<AuditSeverity, number>;
  readonly findings: readonly AuditFinding[];
};

const BANNED_DEPENDENCIES: Record<string, string> = {
  lodash: "Use native modern JS/TS or es-toolkit.",
  "lodash-es": "Use native modern JS/TS or es-toolkit.",
  moment: "Use native ES2026 Temporal.",
  "date-fns": "Use native ES2026 Temporal.",
  dayjs: "Use native ES2026 Temporal.",
  clsx: "Use cn from #/lib/cn.ts.",
  "tailwind-merge": "Use cn from #/lib/cn.ts.",
  classnames: "Use cn from #/lib/cn.ts.",
  "react-hook-form": "Use @tanstack/react-form or React Aria <Form> + useActionState.",
  formik: "Use @tanstack/react-form.",
  "@t3-oss/env-nextjs": "Validate env vars directly with Zod 4 in src/env/{server,client}.ts.",
  "usehooks-ts": "Use foxact re-exported through src/lib/hooks/index.ts.",
  "react-use": "Use foxact re-exported through src/lib/hooks/index.ts.",
  "@uidotdev/usehooks": "Use foxact re-exported through src/lib/hooks/index.ts.",
  zustand: "Follow the Mold state hierarchy (RSC, nuqs, TanStack Query, opt-in Jotai).",
  redux: "Follow the Mold state hierarchy.",
  "@reduxjs/toolkit": "Follow the Mold state hierarchy.",
};

const BANNED_PREFIXES = ["@radix-ui/", "@base-ui/", "@headlessui/", "@hookform/"];

const REQUIRED_TS_FLAGS = [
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
] as const;

const IGNORE_DIRS = new Set([
  "node_modules",
  ".git",
  ".next",
  "out",
  "dist",
  "coverage",
  ".turbo",
  ".moon",
  ".agents",
  "target",
  ".terraform",
]);

async function walkFiles(dir: string, out: string[] = []): Promise<string[]> {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return out;
  }
  for (const entry of entries) {
    if (IGNORE_DIRS.has(entry.name)) continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      await walkFiles(full, out);
    } else if (entry.isFile()) {
      out.push(full);
    }
  }
  return out;
}

async function readJsonSafe<T>(filePath: string): Promise<T | null> {
  try {
    return JSON.parse(await readFile(filePath, "utf8")) as T;
  } catch {
    return null;
  }
}

export async function auditProject(projectPath: string): Promise<AuditReport> {
  const projectRoot = resolve(projectPath);
  const findings: AuditFinding[] = [];

  // 1. Skill hygiene
  const skillsReport = await scanSkills({ projectPath: projectRoot });
  for (const overlap of skillsReport.projectOverlapsGlobal) {
    findings.push({
      severity: "hygiene",
      category: "skills",
      message: `Project skill "${overlap.name}" duplicates global skill (${overlap.globalLocations.map((l) => l.origin).join(", ")}). Remove from .agents/skills/.`,
      file: relative(projectRoot, overlap.projectPath),
    });
  }
  for (const dup of skillsReport.globalDuplicates) {
    findings.push({
      severity: "hygiene",
      category: "skills",
      message: `Global skill "${dup.name}" is installed in multiple locations (${dup.locations.map((l) => l.path).join(", ")}).`,
    });
  }

  // Detect active stacks so non-applicable rules never fire false positives.
  const hasJs = existsSync(join(projectRoot, "package.json")) || existsSync(join(projectRoot, "apps", "web", "package.json"));
  const hasMoon = existsSync(join(projectRoot, ".moon", "workspace.yml"));
  const hasLegacyTurbo = existsSync(join(projectRoot, "turbo.json")) || existsSync(join(projectRoot, "turbo.jsonc"));
  const rustRoot = existsSync(join(projectRoot, "services", "api", "Cargo.toml"))
    ? join(projectRoot, "services", "api")
    : existsSync(join(projectRoot, "Cargo.toml"))
      ? projectRoot
      : null;
  const tfRoot = existsSync(join(projectRoot, "infra", "gcp", "terraform.tf"))
    ? join(projectRoot, "infra", "gcp")
    : existsSync(join(projectRoot, "terraform.tf"))
      ? projectRoot
      : null;

  // 1b. Legacy Turborepo migration check (Turborepo dropped in Mold v2.0)
  if (hasLegacyTurbo) {
    findings.push({
      severity: "recommended",
      category: "monorepo",
      message:
        "Legacy turbo.json detected. Mold v2.0 standardizes monorepos on Moon (titon.dev/moon). Migrate with `moon init && moon extension add migrate-turborepo && moon ext migrate-turborepo -- --cleanup`.",
      file: "turbo.json",
    });
  }

  // 1c. Moon monorepo checks
  if (hasMoon) {
    if (!existsSync(join(projectRoot, ".moon", "toolchains.yml"))) {
      findings.push({
        severity: "recommended",
        category: "monorepo",
        message: "Moon workspace is missing .moon/toolchains.yml (plural — Moon v2+/v3 format).",
      });
    }
    const workspaceYml = await readFile(join(projectRoot, ".moon", "workspace.yml"), "utf8");
    if (/https?:\/\/(titon|moonrepo)\.dev\/schemas/.test(workspaceYml)) {
      findings.push({
        severity: "recommended",
        category: "monorepo",
        message: "Replace deprecated remote $schema URL with local `./cache/schemas/workspace.json`.",
        file: ".moon/workspace.yml",
      });
    }
    const dockerignorePath = join(projectRoot, ".dockerignore");
    if (existsSync(dockerignorePath)) {
      const dockerignore = await readFile(dockerignorePath, "utf8");
      if (!/\.moon\/cache/.test(dockerignore)) {
        findings.push({
          severity: "recommended",
          category: "monorepo",
          message: "Add `.moon/cache` to root .dockerignore per Moon Docker guidelines.",
          file: ".dockerignore",
        });
      }
    }
  }

  // 1d. Universal Antigravity harness checks
  const agentsMdPath = join(projectRoot, "AGENTS.md");
  if (!existsSync(agentsMdPath)) {
    findings.push({ severity: "recommended", category: "harness", message: "Missing AGENTS.md." });
  } else {
    const agentsBytes = Buffer.byteLength(await readFile(agentsMdPath, "utf8"), "utf8");
    if (agentsBytes > 24 * 1024) {
      findings.push({
        severity: "critical",
        category: "harness",
        message: `AGENTS.md is ${agentsBytes} bytes (exceeds Antigravity's 24 KB per-file rule cap).`,
        file: "AGENTS.md",
      });
    }
  }

  if (!existsSync(join(projectRoot, ".agents", "hooks.json"))) {
    findings.push({ severity: "recommended", category: "harness", message: "Missing .agents/hooks.json." });
  }

  // 2. JS / Next.js checks (only when package.json is present)
  if (hasJs) {
  const appRoot = existsSync(join(projectRoot, "apps", "web", "package.json"))
    ? join(projectRoot, "apps", "web")
    : projectRoot;

  type PackageJson = {
    type?: string;
    packageManager?: string;
    imports?: Record<string, string>;
    dependencies?: Record<string, string>;
    devDependencies?: Record<string, string>;
    scripts?: Record<string, string>;
  };

  const rootPkg = await readJsonSafe<PackageJson>(join(projectRoot, "package.json"));
  const appPkg = appRoot === projectRoot ? rootPkg : await readJsonSafe<PackageJson>(join(appRoot, "package.json"));

  if (!rootPkg) {
    findings.push({ severity: "critical", category: "toolchain", message: "Missing root package.json." });
  } else {
    if (rootPkg.type !== "module") {
      findings.push({
        severity: "recommended",
        category: "toolchain",
        message: 'Root package.json must set "type": "module" (ESM-only).',
        file: "package.json",
      });
    }
    if (!rootPkg.packageManager?.startsWith("pnpm@12.")) {
      findings.push({
        severity: "recommended",
        category: "toolchain",
        message: 'Root package.json should declare "packageManager": "pnpm@12.x".',
        file: "package.json",
      });
    }
    if (rootPkg.dependencies?.["turbo"] || rootPkg.devDependencies?.["turbo"]) {
      findings.push({
        severity: "recommended",
        category: "monorepo",
        message: 'Remove legacy "turbo" dependency; Mold v2.0 uses Moon (`@moonrepo/cli`).',
        file: "package.json",
      });
    }
  }

  if (appPkg) {
    if (appPkg.imports?.["#/*"] !== "./src/*") {
      findings.push({
        severity: "recommended",
        category: "toolchain",
        message: 'App package.json should declare "imports": { "#/*": "./src/*" }.',
        file: relative(projectRoot, join(appRoot, "package.json")),
      });
    }

    const allDeps = { ...appPkg.dependencies, ...appPkg.devDependencies };
    for (const [dep, spec] of Object.entries(allDeps)) {
      const bannedMsg = BANNED_DEPENDENCIES[dep];
      if (bannedMsg) {
        findings.push({
          severity: "critical",
          category: "dependencies",
          message: `Disallowed dependency "${dep}" installed. ${bannedMsg}`,
          file: relative(projectRoot, join(appRoot, "package.json")),
        });
      }
      if (BANNED_PREFIXES.some((prefix) => dep.startsWith(prefix))) {
        findings.push({
          severity: "critical",
          category: "dependencies",
          message: `Disallowed dependency "${dep}" installed (banned prefix).`,
          file: relative(projectRoot, join(appRoot, "package.json")),
        });
      }
      if (spec !== "catalog:" && (/^[\^~]0\./.test(spec) || /^[\^~].*-/.test(spec))) {
        findings.push({
          severity: "recommended",
          category: "dependencies",
          message: `Unstable package "${dep}": "${spec}" must be exact-pinned (no ^ or ~).`,
          file: relative(projectRoot, join(appRoot, "package.json")),
        });
      }
    }
  }

  // 3. pnpm-workspace.yaml checks
  const workspaceYamlPath = join(projectRoot, "pnpm-workspace.yaml");
  if (!existsSync(workspaceYamlPath)) {
    findings.push({
      severity: "recommended",
      category: "toolchain",
      message: "Missing pnpm-workspace.yaml (catalog, minimumReleaseAge, allowBuilds, skills.dirs).",
    });
  } else {
    const yaml = await readFile(workspaceYamlPath, "utf8");
    if (!/minimumReleaseAge\s*:/.test(yaml)) {
      findings.push({
        severity: "recommended",
        category: "toolchain",
        message: "pnpm-workspace.yaml is missing minimumReleaseAge supply-chain guard.",
        file: "pnpm-workspace.yaml",
      });
    }
    if (/skills:\s*\n\s*dirs:\s*\n\s*-\s+/.test(yaml)) {
      findings.push({
        severity: "hygiene",
        category: "toolchain",
        message: "Remove non-empty skills.dirs from project pnpm-workspace.yaml (pnpm 12 requires skills.dirs in global config.yaml).",
        file: "pnpm-workspace.yaml",
      });
    }
    for (const line of yaml.split("\n")) {
      const match = /^\s*["']?([@\w/-]+)["']?\s*:\s*["']?([\^~](?:0\.\d+|[^"'\s]+-[^"'\s]+))["']?/.exec(line);
      if (match?.[1] && match[2]) {
        findings.push({
          severity: "recommended",
          category: "dependencies",
          message: `Catalog entry "${match[1]}": "${match[2]}" is 0.x/prerelease and must be exact-pinned.`,
          file: "pnpm-workspace.yaml",
        });
      }
    }
  }

  // 4. tsconfig.json checks
  const tsconfigPath = join(appRoot, "tsconfig.json");
  type TsConfig = { compilerOptions?: Record<string, unknown> };
  const tsconfig = await readJsonSafe<TsConfig>(tsconfigPath);
  if (!tsconfig?.compilerOptions) {
    findings.push({
      severity: "critical",
      category: "typescript",
      message: "Missing or invalid tsconfig.json.",
      file: relative(projectRoot, tsconfigPath),
    });
  } else {
    const opts = tsconfig.compilerOptions;
    if ("baseUrl" in opts) {
      findings.push({
        severity: "recommended",
        category: "typescript",
        message: 'Remove "baseUrl" from tsconfig.json; use package.json "#/*" imports instead.',
        file: relative(projectRoot, tsconfigPath),
      });
    }
    for (const flag of REQUIRED_TS_FLAGS) {
      if (opts[flag] !== true) {
        findings.push({
          severity: "recommended",
          category: "typescript",
          message: `Missing strict TypeScript flag "${flag}: true".`,
          file: relative(projectRoot, tsconfigPath),
        });
      }
    }
    if (opts["allowImportingTsExtensions"] !== true && opts["rewriteRelativeImportExtensions"] !== true) {
      findings.push({
        severity: "recommended",
        category: "typescript",
        message: "Enable allowImportingTsExtensions (apps) or rewriteRelativeImportExtensions (libs).",
        file: relative(projectRoot, tsconfigPath),
      });
    }
  }

  // 5. Next.js, Oxc, Playwright, and Agent Harness checks
  const nextConfigPath = join(appRoot, "next.config.ts");
  let hasCacheComponents = false;
  if (existsSync(nextConfigPath)) {
    const nextConfig = await readFile(nextConfigPath, "utf8");
    if (!/reactCompiler\s*:\s*true/.test(nextConfig)) {
      findings.push({
        severity: "recommended",
        category: "nextjs",
        message: "next.config.ts should enable reactCompiler: true.",
        file: relative(projectRoot, nextConfigPath),
      });
    }
    hasCacheComponents = /cacheComponents\s*:\s*true/.test(nextConfig);
    if (!hasCacheComponents) {
      findings.push({
        severity: "recommended",
        category: "nextjs",
        message: "next.config.ts should enable cacheComponents: true (with partialPrefetching: true).",
        file: relative(projectRoot, nextConfigPath),
      });
    }
  } else {
    findings.push({ severity: "recommended", category: "nextjs", message: "Missing next.config.ts." });
  }

  if (!existsSync(join(projectRoot, ".oxlintrc.json"))) {
    findings.push({ severity: "critical", category: "lint", message: "Missing .oxlintrc.json." });
  }
  if (!existsSync(join(projectRoot, "oxfmt.config.ts"))) {
    findings.push({ severity: "recommended", category: "format", message: "Missing oxfmt.config.ts." });
  }

  const playwrightConfigPath = join(appRoot, "playwright.config.ts");
  if (existsSync(playwrightConfigPath)) {
    const pwRaw = await readFile(playwrightConfigPath, "utf8");
    const pwNoComments = pwRaw.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
    if (/next\s+dev/.test(pwNoComments)) {
      findings.push({
        severity: "critical",
        category: "testing",
        message: "playwright.config.ts runs against `next dev`. Always run E2E against `next build && next start`.",
        file: relative(projectRoot, playwrightConfigPath),
      });
    }
  }

  // 6. Source code boundary & escape scan (src/**)
  const srcDir = join(appRoot, "src");
  if (!existsSync(srcDir)) {
    findings.push({
      severity: "critical",
      category: "architecture",
      message: "Missing mandatory src/ directory.",
      file: relative(projectRoot, appRoot) || ".",
    });
  } else {
    const srcFiles = await walkFiles(srcDir);
    for (const file of srcFiles) {
      if (!/\.(ts|tsx)$/.test(file)) continue;
      const rel = relative(projectRoot, file);
      const relFromSrc = relative(srcDir, file).replaceAll("\\", "/");
      const content = await readFile(file, "utf8");

      // Server-only check
      const isServerFile =
        (relFromSrc.startsWith("server/") || /^features\/[^/]+\/server\//.test(relFromSrc)) &&
        !relFromSrc.endsWith(".test.ts") &&
        !relFromSrc.endsWith(".test.tsx");
      if (isServerFile && !/^import\s+["']server-only["'];?/m.test(content)) {
        findings.push({
          severity: "critical",
          category: "security",
          message: 'Server module is missing `import "server-only";`.',
          file: rel,
        });
      }

      // Cross-feature deep import check
      const featureMatch = /^features\/([^/]+)\//.exec(relFromSrc);
      if (featureMatch?.[1]) {
        const ownFeature = featureMatch[1];
        const importRe = /from\s+["']#\/features\/([^/"']+)\//g;
        let match: RegExpExecArray | null;
        while ((match = importRe.exec(content)) !== null) {
          if (match[1] && match[1] !== ownFeature) {
            findings.push({
              severity: "critical",
              category: "architecture",
              message: `Cross-feature deep import from feature "${ownFeature}" into "${match[1]}". Move shared code to src/domain/, src/lib/, or src/components/ui/.`,
              file: rel,
            });
          }
        }
      }

      // Type escape check: `as unknown as`
      if (/\bas\s+unknown\s+as\b/.test(content)) {
        findings.push({
          severity: "critical",
          category: "typescript",
          message: "Double type assertion (`as unknown as`) is forbidden by Mold v1 rules.",
          file: rel,
        });
      }

      // Manual memoization check (requires justifying comment)
      if (/\b(useMemo|useCallback|React\.memo)\s*\(/.test(content) && !/\/\/\s*memo:/i.test(content)) {
        findings.push({
          severity: "hygiene",
          category: "react-compiler",
          message:
            "Manual useMemo/useCallback/React.memo detected without justifying comment (`// memo: <reason>`). Let React Compiler own memoization.",
          file: rel,
        });
      }

      // cacheComponents incompatibility check: `export const dynamic = "force-dynamic"` under src/app/**
      if (
        hasCacheComponents &&
        relFromSrc.startsWith("app/") &&
        /^\s*export\s+const\s+dynamic\s*=\s*["']force-dynamic["']/m.test(content)
      ) {
        findings.push({
          severity: "critical",
          category: "nextjs",
          message:
            '`export const dynamic = "force-dynamic"` is incompatible with `cacheComponents: true`. Remove it and wrap request-time reads (`cookies()`, `headers()`, `getSession()`, `searchParams`) in `<Suspense>`.',
          file: rel,
        });
      }

      // Generic barrel check
      if (
        /(^|\/)index\.ts$/.test(relFromSrc) &&
        relFromSrc !== "lib/hooks/index.ts" &&
        relFromSrc !== "server/db/index.ts"
      ) {
        findings.push({
          severity: "hygiene",
          category: "architecture",
          message: "Avoid generic index.ts barrel files (only curated facades like src/lib/hooks/index.ts are allowed).",
          file: rel,
        });
      }
    }
  }
  }

  // 7. Rust backend checks (only when Cargo.toml is present)
  if (rustRoot) {
    const rootCargoPath = join(projectRoot, "Cargo.toml");
    const crateCargoPath = join(rustRoot, "Cargo.toml");
    const rootCargo = existsSync(rootCargoPath) ? await readFile(rootCargoPath, "utf8") : "";
    const crateCargo = await readFile(crateCargoPath, "utf8");
    const combinedCargo = `${rootCargo}\n${crateCargo}`;

    if (!/edition\s*=\s*"2024"/.test(crateCargo)) {
      findings.push({
        severity: "recommended",
        category: "rust",
        message: 'Rust crate should use the latest stable edition (`edition = "2024"`).',
        file: relative(projectRoot, crateCargoPath),
      });
    }
    if (!/mod_module_files\s*=\s*"deny"/.test(combinedCargo)) {
      findings.push({
        severity: "recommended",
        category: "rust",
        message: 'Configure `mod_module_files = "deny"` under `[lints.clippy]` (or `[workspace.lints.clippy]`) to enforce named module files.',
        file: relative(projectRoot, rootCargoPath),
      });
    }
    if (/^\s*chrono\s*=/m.test(crateCargo)) {
      findings.push({
        severity: "critical",
        category: "rust",
        message: "Disallowed crate `chrono` detected. Use `jiff` (and `jiff-sqlx`) instead.",
        file: relative(projectRoot, crateCargoPath),
      });
    }
    if (!existsSync(join(projectRoot, "rust-toolchain.toml"))) {
      findings.push({ severity: "recommended", category: "rust", message: "Missing rust-toolchain.toml." });
    }
    if (!existsSync(join(projectRoot, "deny.toml"))) {
      findings.push({ severity: "hygiene", category: "rust", message: "Missing deny.toml for cargo-deny supply-chain checks." });
    }

    const rustSrcDir = join(rustRoot, "src");
    if (existsSync(rustSrcDir)) {
      const rustFiles = await walkFiles(rustSrcDir);
      for (const file of rustFiles) {
        if (file.endsWith("/mod.rs") || file.endsWith("\\mod.rs")) {
          findings.push({
            severity: "critical",
            category: "rust",
            message: "Found `mod.rs` file. Mold enforces named module layout (`foo.rs` + `foo/bar.rs`).",
            file: relative(projectRoot, file),
          });
        }
      }
    }
  }

  // 8. GCP Terraform checks (only when Terraform directory is present)
  if (tfRoot) {
    const mainTfPath = join(tfRoot, "main.tf");
    if (existsSync(mainTfPath)) {
      const mainTf = await readFile(mainTfPath, "utf8");
      if (/google_project_service/.test(mainTf) && !/disable_on_destroy\s*=\s*false/.test(mainTf)) {
        findings.push({
          severity: "critical",
          category: "terraform",
          message: "`google_project_service` must set `disable_on_destroy = false` so teardown never disables project-wide APIs.",
          file: relative(projectRoot, mainTfPath),
        });
      }
    }
    if (!existsSync(join(tfRoot, "scripts", "setup.sh")) || !existsSync(join(tfRoot, "scripts", "teardown.sh"))) {
      findings.push({
        severity: "recommended",
        category: "terraform",
        message: "Terraform GCP stack must include both `scripts/setup.sh` and `scripts/teardown.sh`.",
        file: relative(projectRoot, tfRoot),
      });
    }
    const tfTestsDir = join(tfRoot, "tests");
    const tfTestFiles = existsSync(tfTestsDir) ? (await walkFiles(tfTestsDir)).filter((f) => f.endsWith(".tftest.hcl")) : [];
    if (tfTestFiles.length === 0) {
      findings.push({
        severity: "recommended",
        category: "terraform",
        message: "Add plan-mode `tests/*_unit_test.tftest.hcl` unit tests (with mock_provider).",
        file: relative(projectRoot, tfRoot),
      });
    }
    if (existsSync(join(tfRoot, "terraform.tfstate")) || existsSync(join(tfRoot, "terraform.tfvars"))) {
      findings.push({
        severity: "critical",
        category: "terraform",
        message: "Never commit terraform.tfstate or terraform.tfvars (commit terraform.tfvars.example instead).",
        file: relative(projectRoot, tfRoot),
      });
    }
  }

  const counts: Record<AuditSeverity, number> = {
    critical: findings.filter((f) => f.severity === "critical").length,
    recommended: findings.filter((f) => f.severity === "recommended").length,
    hygiene: findings.filter((f) => f.severity === "hygiene").length,
  };

  return { projectRoot, counts, findings };
}

function formatMarkdown(report: AuditReport): string {
  const lines: string[] = [];
  lines.push("# Mold v1.3 Automated Audit Report");
  lines.push("");
  lines.push(`- **Project:** \`${report.projectRoot}\``);
  lines.push(
    `- **Findings:** ${report.counts.critical} Critical · ${report.counts.recommended} Recommended · ${report.counts.hygiene} Hygiene`,
  );
  lines.push("");

  for (const severity of ["critical", "recommended", "hygiene"] as const) {
    const group = report.findings.filter((f) => f.severity === severity);
    if (group.length === 0) continue;
    lines.push(`## ${severity.charAt(0).toUpperCase()}${severity.slice(1)} (${group.length})`);
    for (const item of group) {
      const loc = item.file ? ` (\`${item.file}\`)` : "";
      lines.push(`- **[${item.category}]** ${item.message}${loc}`);
    }
    lines.push("");
  }

  if (report.findings.length === 0) {
    lines.push("All automated Mold v1.3 checks passed with zero findings.");
  }

  return lines.join("\n");
}

function isMainModule(metaUrl: string): boolean {
  const entry = process.argv[1];
  if (!entry) return false;
  try {
    return realpathSync(fileURLToPath(metaUrl)) === realpathSync(resolve(entry));
  } catch {
    return fileURLToPath(metaUrl) === resolve(entry);
  }
}

const isDirectRun = isMainModule(import.meta.url);

if (isDirectRun) {
  let projectPath = ".";
  let json = false;
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--json") json = true;
    else if (argv[i] === "--project" && argv[i + 1]) {
      projectPath = argv[i + 1] ?? ".";
      i += 1;
    }
  }

  const report = await auditProject(projectPath);
  if (json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    console.log(formatMarkdown(report));
  }
}
