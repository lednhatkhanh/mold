import { execFileSync } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { scanSkills } from "./check-global-skills.ts";

type Topology = "single" | "monorepo";

type ScaffoldOptions = {
  readonly targetDir: string;
  readonly projectName: string;
  readonly topology: Topology;
  readonly drizzle: boolean;
  readonly auth: boolean;
  readonly query: boolean;
  readonly minimal: boolean;
  readonly force: boolean;
  readonly install: boolean;
  readonly installSkills: boolean;
};

type BaselineFile = {
  readonly nodeLts?: { readonly major?: number; readonly version?: string };
  readonly packages?: Record<
    string,
    {
      readonly pinnedUnstable?: boolean;
      readonly versions?: Record<string, string>;
    }
  >;
};

const __dirname = dirname(fileURLToPath(import.meta.url));
const moldRoot = dirname(__dirname);
const templatesDir = join(moldRoot, "skills", "mold-init", "resources", "templates");

function parseArgs(argv: readonly string[]): ScaffoldOptions {
  let targetDir = ".";
  let projectName = "";
  let topology: Topology = "single";
  let drizzle = false;
  let auth = false;
  let query = false;
  let minimal = false;
  let force = false;
  let install = false;
  let installSkills = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--target" && argv[i + 1]) {
      targetDir = argv[i + 1] ?? ".";
      i += 1;
    } else if (arg === "--name" && argv[i + 1]) {
      projectName = argv[i + 1] ?? "";
      i += 1;
    } else if (arg === "--topology" && argv[i + 1]) {
      const next = argv[i + 1];
      if (next === "single" || next === "monorepo") {
        topology = next;
      } else {
        throw new Error(`Invalid --topology "${String(next)}". Expected "single" or "monorepo".`);
      }
      i += 1;
    } else if (arg === "--drizzle") {
      drizzle = true;
    } else if (arg === "--auth") {
      auth = true;
    } else if (arg === "--query") {
      query = true;
    } else if (arg === "--minimal") {
      minimal = true;
    } else if (arg === "--force") {
      force = true;
    } else if (arg === "--install") {
      install = true;
    } else if (arg === "--skills") {
      installSkills = true;
    }
  }

  const absTarget = resolve(targetDir);
  const rawName = projectName || basename(absTarget);
  const safeName = rawName
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, "-")
    .replace(/^-+|-+$/g, "") || "mold-app";

  return {
    targetDir: absTarget,
    projectName: safeName,
    topology,
    drizzle,
    auth,
    query,
    minimal,
    force,
    install,
    installSkills,
  };
}

function detectPnpmVersion(fallback: string): string {
  try {
    return execFileSync("pnpm", ["-v"], { encoding: "utf8" }).trim() || fallback;
  } catch {
    return fallback;
  }
}

function detectNodeMajor(fallback: number): number {
  const parsed = Number.parseInt(process.versions.node.split(".")[0] ?? "", 10);
  return Number.isFinite(parsed) && parsed >= 20 ? parsed : fallback;
}

function pkgVersionSpec(baseline: BaselineFile, name: string, fallback: string, preferTag: "latest" | "rc" = "latest"): string {
  const entry = baseline.packages?.[name];
  const ver = entry?.versions?.[preferTag] ?? entry?.versions?.["latest"] ?? fallback;
  const isUnstable =
    Boolean(entry?.pinnedUnstable) || ver.startsWith("0.") || ver.includes("-");
  return isUnstable ? ver : `^${ver}`;
}

async function writeRendered(
  destPath: string,
  content: string,
  force: boolean,
  written: string[],
  skipped: string[],
): Promise<void> {
  if (!force && existsSync(destPath)) {
    skipped.push(destPath);
    return;
  }
  await mkdir(dirname(destPath), { recursive: true });
  await writeFile(destPath, content, "utf8");
  written.push(destPath);
}

async function copyTemplate(
  relTemplate: string,
  destPath: string,
  replacements: Record<string, string>,
  force: boolean,
  written: string[],
  skipped: string[],
): Promise<void> {
  let content = await readFile(join(templatesDir, relTemplate), "utf8");
  for (const [token, value] of Object.entries(replacements)) {
    content = content.replaceAll(token, value);
  }
  await writeRendered(destPath, content, force, written, skipped);
}

function buildPnpmWorkspaceYaml(
  opts: ScaffoldOptions,
  catalog: Record<string, string>,
): string {
  const lines: string[] = [];
  if (opts.topology === "monorepo") {
    lines.push("packages:");
    lines.push('  - "apps/*"');
    lines.push('  - "packages/*"');
    lines.push("");
  }

  lines.push("# Supply-chain quarantine (minutes). 1440 = 1 day.");
  lines.push("minimumReleaseAge: 1440");
  lines.push("");
  lines.push("# Explicit allowlist for dependency lifecycle scripts.");
  lines.push("allowBuilds:");
  lines.push("  lefthook: true");
  lines.push("");

  if (opts.drizzle) {
    lines.push("# pnpm 12 native dependency agent skills (set skills.dirs globally in ~/.config/pnpm/config.yaml).");
    lines.push("permissions:");
    lines.push("  drizzle-kit:");
    lines.push("    skills: true");
    lines.push("");
  }

  lines.push("# Centralized dependency versions; all 0.x, beta, and rc packages are exact-pinned.");
  lines.push("catalog:");
  for (const [name, spec] of Object.entries(catalog).sort(([a], [b]) => a.localeCompare(b))) {
    const key = name.startsWith("@") ? `"${name}"` : name;
    lines.push(`  ${key}: "${spec}"`);
  }
  lines.push("");
  return lines.join("\n");
}

function buildAppPackageJson(
  opts: ScaffoldOptions,
  nodeMajor: number,
  pnpmVersion: string,
  isRootSingle: boolean,
): Record<string, unknown> {
  const dependencies: Record<string, string> = {
    "@tanstack/react-form": "catalog:",
    cn: "catalog:",
    "es-toolkit": "catalog:",
    foxact: "catalog:",
    next: "catalog:",
    "next-safe-action": "catalog:",
    nuqs: "catalog:",
    react: "catalog:",
    "react-aria": "catalog:",
    "react-aria-components": "catalog:",
    "react-dom": "catalog:",
    "server-only": "catalog:",
    zod: "catalog:",
  };

  if (opts.query) dependencies["@tanstack/react-query"] = "catalog:";
  if (opts.drizzle) dependencies["drizzle-orm"] = "catalog:";
  if (opts.auth) dependencies["better-auth"] = "catalog:";

  const devDependencies: Record<string, string> = {
    "@axe-core/playwright": "catalog:",
    "@playwright/test": "catalog:",
    "@shadcn/lint": "catalog:",
    "@tailwindcss/postcss": "catalog:",
    "@types/node": "catalog:",
    "@types/react": "catalog:",
    "@types/react-dom": "catalog:",
    knip: "catalog:",
    lefthook: "catalog:",
    oxfmt: "catalog:",
    oxlint: "catalog:",
    "oxlint-tsgolint": "catalog:",
    tailwindcss: "catalog:",
    typescript: "catalog:",
    vitest: "catalog:",
  };

  if (opts.drizzle) devDependencies["drizzle-kit"] = "catalog:";

  const testChangedCmd =
    "git rev-parse --verify HEAD >/dev/null 2>&1 && vitest run --changed --passWithNoTests || vitest run --passWithNoTests";

  const scripts: Record<string, string> = {
    dev: "next dev --turbopack",
    build: "next build",
    start: "next start",
    typecheck: "tsc --noEmit",
    lint: "oxlint --type-aware --deny-warnings --format=agent",
    format: "oxfmt",
    "format:check": "oxfmt --check",
    test: "vitest run --passWithNoTests",
    "test:changed": testChangedCmd,
    e2e: "playwright test",
    "verify:fast": "pnpm format:check && pnpm typecheck && pnpm lint && pnpm test:changed",
    verify: "pnpm format:check && pnpm typecheck && pnpm lint && pnpm exec knip && pnpm test && pnpm build && pnpm e2e",
  };

  if (opts.drizzle) {
    scripts["db:generate"] = "drizzle-kit generate";
    scripts["db:migrate"] = "drizzle-kit migrate";
  }

  return {
    name: isRootSingle ? opts.projectName : `@${opts.projectName}/web`,
    private: true,
    type: "module",
    ...(isRootSingle
      ? {
          engines: { node: `>=${nodeMajor}` },
          packageManager: `pnpm@${pnpmVersion}`,
        }
      : {}),
    imports: {
      "#/*": "./src/*",
    },
    scripts,
    dependencies: Object.fromEntries(Object.entries(dependencies).sort(([a], [b]) => a.localeCompare(b))),
    devDependencies: Object.fromEntries(Object.entries(devDependencies).sort(([a], [b]) => a.localeCompare(b))),
  };
}

function buildMonorepoRootPackageJson(
  opts: ScaffoldOptions,
  nodeMajor: number,
  pnpmVersion: string,
): Record<string, unknown> {
  return {
    name: opts.projectName,
    private: true,
    type: "module",
    engines: { node: `>=${nodeMajor}` },
    packageManager: `pnpm@${pnpmVersion}`,
    scripts: {
      dev: "turbo run dev",
      build: "turbo run build",
      typecheck: "turbo run typecheck",
      lint: "oxlint --type-aware --deny-warnings --format=agent",
      format: "oxfmt",
      "format:check": "oxfmt --check",
      test: "turbo run test",
      "test:changed": "turbo run test:changed",
      e2e: "turbo run e2e",
      "verify:fast": "pnpm format:check && pnpm typecheck && pnpm lint && pnpm test:changed",
      verify: "pnpm format:check && pnpm typecheck && pnpm lint && pnpm exec knip && pnpm test && pnpm build && pnpm e2e",
    },
    devDependencies: {
      "@shadcn/lint": "catalog:",
      knip: "catalog:",
      lefthook: "catalog:",
      oxfmt: "catalog:",
      oxlint: "catalog:",
      "oxlint-tsgolint": "catalog:",
      turbo: "catalog:",
      typescript: "catalog:",
    },
  };
}

export async function scaffoldProject(opts: ScaffoldOptions): Promise<{
  readonly written: readonly string[];
  readonly skipped: readonly string[];
  readonly skillCommands: readonly string[];
  readonly reusedGlobalSkills: readonly string[];
}> {
  const baseline = JSON.parse(await readFile(join(moldRoot, "baseline.json"), "utf8")) as BaselineFile;
  const nodeMajor = detectNodeMajor(baseline.nodeLts?.major ?? 26);
  const pnpmVersion = detectPnpmVersion(baseline.packages?.["pnpm"]?.versions?.["latest"] ?? "12.30.1");

  const catalog: Record<string, string> = {
    "@axe-core/playwright": "^4.10.2",
    "@playwright/test": pkgVersionSpec(baseline, "@playwright/test", "1.66.1"),
    "@shadcn/lint": pkgVersionSpec(baseline, "@shadcn/lint", "0.2.5"),
    "@tailwindcss/postcss": pkgVersionSpec(baseline, "tailwindcss", "4.3.5"),
    "@tanstack/react-form": pkgVersionSpec(baseline, "@tanstack/react-form", "1.33.6"),
    "@types/node": `^${nodeMajor}.0.0`,
    "@types/react": "^19.0.0",
    "@types/react-dom": "^19.0.0",
    cn: pkgVersionSpec(baseline, "cn", "0.5.2"),
    "es-toolkit": pkgVersionSpec(baseline, "es-toolkit", "1.54.0"),
    foxact: pkgVersionSpec(baseline, "foxact", "0.3.14"),
    knip: pkgVersionSpec(baseline, "knip", "6.57.0"),
    lefthook: pkgVersionSpec(baseline, "lefthook", "2.3.3"),
    next: pkgVersionSpec(baseline, "next", "16.5.3"),
    "next-safe-action": pkgVersionSpec(baseline, "next-safe-action", "8.7.4"),
    nuqs: pkgVersionSpec(baseline, "nuqs", "2.10.3"),
    oxfmt: pkgVersionSpec(baseline, "oxfmt", "0.84.0"),
    oxlint: pkgVersionSpec(baseline, "oxlint", "1.99.0"),
    "oxlint-tsgolint": pkgVersionSpec(baseline, "oxlint-tsgolint", "7.1.2000"),
    react: pkgVersionSpec(baseline, "react", "19.3.1"),
    "react-aria": pkgVersionSpec(baseline, "react-aria", "3.54.0"),
    "react-aria-components": pkgVersionSpec(baseline, "react-aria-components", "1.23.0"),
    "react-dom": pkgVersionSpec(baseline, "react-dom", "19.3.1"),
    "server-only": "0.0.1",
    tailwindcss: pkgVersionSpec(baseline, "tailwindcss", "4.3.5"),
    typescript: pkgVersionSpec(baseline, "typescript", "7.1.2"),
    vitest: pkgVersionSpec(baseline, "vitest", "5.1.2"),
    zod: pkgVersionSpec(baseline, "zod", "4.6.7"),
  };

  if (opts.topology === "monorepo") {
    catalog["turbo"] = pkgVersionSpec(baseline, "turbo", "2.11.17");
  }
  if (opts.query) {
    catalog["@tanstack/react-query"] = pkgVersionSpec(baseline, "@tanstack/react-query", "5.108.9");
  }
  if (opts.drizzle) {
    catalog["drizzle-orm"] = pkgVersionSpec(baseline, "drizzle-orm", "1.0.0-rc.6", "rc");
    catalog["drizzle-kit"] = pkgVersionSpec(baseline, "drizzle-kit", "1.0.0-rc.6", "rc");
  }
  if (opts.auth) {
    catalog["better-auth"] = pkgVersionSpec(baseline, "better-auth", "1.7.31");
  }

  const root = opts.targetDir;
  const appRoot = opts.topology === "monorepo" ? join(root, "apps", "web") : root;
  const stylesheetPath = opts.topology === "monorepo" ? "apps/web/src/app/globals.css" : "src/app/globals.css";
  const replacements = {
    __PROJECT_NAME__: opts.projectName,
    __STYLESHEET_PATH__: stylesheetPath,
  };

  const written: string[] = [];
  const skipped: string[] = [];

  // Root files
  await writeRendered(join(root, ".nvmrc"), `${nodeMajor}\n`, opts.force, written, skipped);
  await copyTemplate("gitignore.tmpl", join(root, ".gitignore"), replacements, opts.force, written, skipped);
  await copyTemplate("AGENTS.md.tmpl", join(root, "AGENTS.md"), replacements, opts.force, written, skipped);
  await copyTemplate("hooks.json.tmpl", join(root, ".agents", "hooks.json"), replacements, opts.force, written, skipped);
  await copyTemplate("hooks/post-edit.ts", join(root, ".agents", "hooks", "post-edit.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("hooks/on-stop.ts", join(root, ".agents", "hooks", "on-stop.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("oxlintrc.json.tmpl", join(root, ".oxlintrc.json"), replacements, opts.force, written, skipped);
  await copyTemplate("oxfmt.config.ts.tmpl", join(root, "oxfmt.config.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("knip.json.tmpl", join(root, "knip.json"), replacements, opts.force, written, skipped);
  await copyTemplate("lefthook.yml.tmpl", join(root, "lefthook.yml"), replacements, opts.force, written, skipped);
  await writeRendered(
    join(root, "pnpm-workspace.yaml"),
    buildPnpmWorkspaceYaml(opts, catalog),
    opts.force,
    written,
    skipped,
  );

  if (opts.topology === "monorepo") {
    await copyTemplate("turbo.json.tmpl", join(root, "turbo.json"), replacements, opts.force, written, skipped);
    await copyTemplate("tsconfig.base.json.tmpl", join(root, "tsconfig.base.json"), replacements, opts.force, written, skipped);
    await writeRendered(
      join(root, "package.json"),
      `${JSON.stringify(buildMonorepoRootPackageJson(opts, nodeMajor, pnpmVersion), null, 2)}\n`,
      opts.force,
      written,
      skipped,
    );
    await writeRendered(
      join(appRoot, "package.json"),
      `${JSON.stringify(buildAppPackageJson(opts, nodeMajor, pnpmVersion, false), null, 2)}\n`,
      opts.force,
      written,
      skipped,
    );
  } else {
    await writeRendered(
      join(root, "package.json"),
      `${JSON.stringify(buildAppPackageJson(opts, nodeMajor, pnpmVersion, true), null, 2)}\n`,
      opts.force,
      written,
      skipped,
    );
  }

  // App config files
  await copyTemplate("tsconfig.json.tmpl", join(appRoot, "tsconfig.json"), replacements, opts.force, written, skipped);
  await copyTemplate("next.config.ts.tmpl", join(appRoot, "next.config.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("postcss.config.mjs.tmpl", join(appRoot, "postcss.config.mjs"), replacements, opts.force, written, skipped);
  await copyTemplate("vitest.config.ts.tmpl", join(appRoot, "vitest.config.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("playwright.config.ts.tmpl", join(appRoot, "playwright.config.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("e2e-home.spec.ts.tmpl", join(appRoot, "e2e", "home.spec.ts"), replacements, opts.force, written, skipped);

  // App source starters
  const srcDir = join(appRoot, "src");
  await copyTemplate("globals.css.tmpl", join(srcDir, "app", "globals.css"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/app-layout.tsx", join(srcDir, "app", "layout.tsx"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/app-page.tsx", join(srcDir, "app", "page.tsx"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/env.d.ts", join(srcDir, "env", "env.d.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/env-server.ts", join(srcDir, "env", "server.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/env-client.ts", join(srcDir, "env", "client.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/cn.ts", join(srcDir, "lib", "cn.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/result.ts", join(srcDir, "lib", "result.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/result.test.ts", join(srcDir, "lib", "result.test.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/hooks-index.ts", join(srcDir, "lib", "hooks", "index.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/safe-action.ts", join(srcDir, "lib", "safe-action.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/form.ts", join(srcDir, "lib", "form.ts"), replacements, opts.force, written, skipped);
  await copyTemplate("src-starters/form.test.ts", join(srcDir, "lib", "form.test.ts"), replacements, opts.force, written, skipped);

  if (!opts.minimal) {
    await copyTemplate("src-starters/ui/button.tsx", join(srcDir, "components", "ui", "button.tsx"), replacements, opts.force, written, skipped);
    await copyTemplate("src-starters/ui/text-field.tsx", join(srcDir, "components", "ui", "text-field.tsx"), replacements, opts.force, written, skipped);
    await copyTemplate("src-starters/ui/form/form-text-field.tsx", join(srcDir, "components", "ui", "form", "form-text-field.tsx"), replacements, opts.force, written, skipped);
  }

  // Global-skill aware project skill installation commands
  const skillScan = await scanSkills();
  const globalSet = new Set(skillScan.globalSkills.map((s) => s.name));
  const reusedGlobalSkills = [
    "next-dev-loop",
    "next-bundle-optimizer",
    "next-performance",
    "playwright-cli",
    "typescript-magician",
    "node",
    "postgres",
    "vercel-composition-patterns",
    "web-design-guidelines",
    "react-best-practices",
  ].filter((name) => globalSet.has(name));

  const skillCommands: string[] = [];
  if (!globalSet.has("react-aria")) {
    skillCommands.push("pnpm dlx skills add https://react-aria.adobe.com -p -y");
  }
  if (!globalSet.has("es-toolkit")) {
    skillCommands.push("pnpm dlx skills add toss/es-toolkit -p -y");
  }
  const safeActionExcludes = ["safe-action-forms"];
  if (!opts.auth) safeActionExcludes.push("safe-action-better-auth");
  if (!opts.query) safeActionExcludes.push("safe-action-tanstack-query");
  skillCommands.push(
    `pnpm dlx skills add next-safe-action/skills -p ${safeActionExcludes.map((e) => `--exclude ${e}`).join(" ")} -y`,
  );
  if (opts.topology === "monorepo" && !globalSet.has("turborepo")) {
    skillCommands.push("pnpm dlx skills add vercel/turborepo -p -y");
  }
  if (opts.auth && !globalSet.has("better-auth")) {
    skillCommands.push("pnpm dlx skills add better-auth/skills -p -y");
  }

  if (opts.install) {
    execFileSync("pnpm", ["install"], { cwd: root, stdio: "inherit" });
  }

  if (opts.installSkills) {
    for (const cmd of skillCommands) {
      const parts = cmd.split(" ");
      const bin = parts[0];
      if (bin) {
        execFileSync(bin, parts.slice(1), { cwd: root, stdio: "inherit" });
      }
    }
  }

  return { written, skipped, skillCommands, reusedGlobalSkills };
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
  const opts = parseArgs(process.argv.slice(2));
  const result = await scaffoldProject(opts);
  console.log(`Scaffolded Mold v1.3 (${opts.topology}) in ${opts.targetDir}`);
  console.log(`- Written files: ${result.written.length}`);
  if (result.skipped.length > 0) {
    console.log(`- Skipped existing files: ${result.skipped.length} (pass --force to overwrite)`);
  }
  console.log(`- Reused global skills (${result.reusedGlobalSkills.length}): ${result.reusedGlobalSkills.join(", ") || "none"}`);
  if (!opts.installSkills) {
    console.log("- Project skill commands to run:");
    for (const cmd of result.skillCommands) {
      console.log(`  ${cmd}`);
    }
  }
}
