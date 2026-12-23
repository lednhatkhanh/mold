import { execFileSync } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { chmod, mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { scanSkills } from "./check-global-skills.ts";

export type Topology = "single" | "monorepo";
export type Stack = "nextjs" | "rust" | "go";

export type ScaffoldOptions = {
  readonly targetDir: string;
  readonly projectName: string;
  readonly topology: Topology;
  readonly stacks: readonly Stack[];
  readonly terraform: boolean;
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
  readonly rustStable?: { readonly version?: string; readonly edition?: string };
  readonly terraform?: {
    readonly version?: string;
    readonly providers?: Record<string, string>;
  };
  readonly packages?: Record<
    string,
    {
      readonly pinnedUnstable?: boolean;
      readonly versions?: Record<string, string>;
    }
  >;
  readonly crates?: Record<string, { readonly version?: string }>;
};

const __dirname = dirname(fileURLToPath(import.meta.url));
const moldRoot = dirname(__dirname);
const initTemplatesDir = join(moldRoot, "skills", "mold-init", "resources", "templates");
const rustTemplatesDir = join(moldRoot, "skills", "mold-add-rust", "resources", "templates");
const tfTemplatesDir = join(moldRoot, "skills", "mold-add-terraform", "resources", "templates");

function parseStacks(raw: string): Stack[] {
  const valid = new Set<Stack>(["nextjs", "rust", "go"]);
  const parsed: Stack[] = [];
  for (const part of raw.split(",")) {
    const s = part.trim().toLowerCase() as Stack;
    if (!s) continue;
    if (!valid.has(s)) {
      throw new Error(`Invalid stack "${part}". Expected comma-separated values from: nextjs, rust, go.`);
    }
    if (!parsed.includes(s)) parsed.push(s);
  }
  if (parsed.length === 0) {
    throw new Error("At least one stack must be specified (e.g. --stacks nextjs or --stacks rust).");
  }
  return parsed;
}

function parseArgs(argv: readonly string[]): ScaffoldOptions {
  let targetDir = ".";
  let projectName = "";
  let topology: Topology = "single";
  let stacks: Stack[] = ["nextjs"];
  let terraform = false;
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
    } else if ((arg === "--stacks" || arg === "--stack") && argv[i + 1]) {
      stacks = parseStacks(argv[i + 1] ?? "nextjs");
      i += 1;
    } else if (arg === "--terraform") {
      terraform = true;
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

  if (topology === "single" && stacks.length > 1) {
    throw new Error(`Multiple stacks (${stacks.join(", ")}) require --topology monorepo (Moon).`);
  }
  if (topology === "single" && stacks[0] === "go") {
    throw new Error("Standalone Go templates are planned; use --topology monorepo --stacks nextjs,go or rust.");
  }

  const absTarget = resolve(targetDir);
  const rawName = projectName || basename(absTarget);
  const safeName =
    rawName
      .toLowerCase()
      .replace(/[^a-z0-9-]+/g, "-")
      .replace(/^-+|-+$/g, "") || "mold-app";

  return {
    targetDir: absTarget,
    projectName: safeName,
    topology,
    stacks,
    terraform,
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

function detectRustVersion(fallback: string): string {
  try {
    const out = execFileSync("rustc", ["--version"], { encoding: "utf8" }).trim();
    const match = out.match(/rustc\s+([0-9]+\.[0-9]+\.[0-9]+)/);
    return match?.[1] ?? fallback;
  } catch {
    return fallback;
  }
}

function pkgVersionSpec(
  baseline: BaselineFile,
  name: string,
  fallback: string,
  preferTag: "latest" | "rc" = "latest",
): string {
  const entry = baseline.packages?.[name];
  const ver = entry?.versions?.[preferTag] ?? entry?.versions?.["latest"] ?? fallback;
  const isUnstable = Boolean(entry?.pinnedUnstable) || ver.startsWith("0.") || ver.includes("-");
  return isUnstable ? ver : `^${ver}`;
}

function crateMajorMinor(baseline: BaselineFile, name: string, fallback: string): string {
  const raw = baseline.crates?.[name]?.version ?? fallback;
  const parts = raw.split(".");
  if (parts[0] === "0" && parts[1]) return `0.${parts[1]}`;
  return parts[0] ?? fallback;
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

async function copyFrom(
  baseDir: string,
  relTemplate: string,
  destPath: string,
  replacements: Record<string, string>,
  force: boolean,
  written: string[],
  skipped: string[],
  executable = false,
): Promise<void> {
  let content = await readFile(join(baseDir, relTemplate), "utf8");
  for (const [token, value] of Object.entries(replacements)) {
    content = content.replaceAll(token, value);
  }
  await writeRendered(destPath, content, force, written, skipped);
  if (executable && existsSync(destPath)) {
    await chmod(destPath, 0o755);
  }
}

function buildPnpmWorkspaceYaml(opts: ScaffoldOptions, catalog: Record<string, string>): string {
  const lines: string[] = [];
  if (opts.topology === "monorepo") {
    lines.push("packages:", '  - "apps/*"', '  - "packages/*"', "");
  }
  lines.push(
    "# Supply-chain protection (minutes): wait 24h before adopting brand-new releases",
    "minimumReleaseAge: 1440",
    "",
    "# Explicit lifecycle-script allowlist (block everything else by default)",
    "allowBuilds:",
    "  lefthook: true",
    "  sharp: true",
    '  "@parcel/watcher": true',
    "",
    "# pnpm 12 native skills: configure `skills.dirs: [\".agents/skills\"]` globally in",
    "# ~/.config/pnpm/config.yaml, then approve per-project with `pnpm approve <pkg>`.",
    "",
    "# Centralized dependency catalog (unstable 0.x / beta / rc packages are exact-pinned)",
    "catalog:",
  );
  for (const key of Object.keys(catalog).sort()) {
    const val = catalog[key];
    const formattedKey = /[@/:]/.test(key) ? `"${key}"` : key;
    lines.push(`  ${formattedKey}: "${val}"`);
  }
  return `${lines.join("\n")}\n`;
}

function buildAppPackageJson(
  opts: ScaffoldOptions,
  nodeMajor: number,
  pnpmVersion: string,
  isRootSingle: boolean,
): Record<string, unknown> {
  const dependencies: Record<string, string> = {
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
    "@tanstack/react-form": "catalog:",
    zod: "catalog:",
  };

  if (opts.query) dependencies["@tanstack/react-query"] = "catalog:";
  if (opts.drizzle) dependencies["drizzle-orm"] = "catalog:";
  if (opts.auth) dependencies["better-auth"] = "catalog:";

  const devDependencies: Record<string, string> = {
    "@axe-core/playwright": "catalog:",
    "@playwright/test": "catalog:",
    "@tailwindcss/postcss": "catalog:",
    "@types/node": "catalog:",
    "@types/react": "catalog:",
    "@types/react-dom": "catalog:",
    tailwindcss: "catalog:",
    typescript: "catalog:",
    vitest: "catalog:",
  };

  if (isRootSingle) {
    devDependencies["@shadcn/lint"] = "catalog:";
    devDependencies["knip"] = "catalog:";
    devDependencies["lefthook"] = "catalog:";
    devDependencies["oxfmt"] = "catalog:";
    devDependencies["oxlint"] = "catalog:";
    devDependencies["oxlint-tsgolint"] = "catalog:";
  }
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
    verify:
      "pnpm format:check && pnpm typecheck && pnpm lint && pnpm exec knip && pnpm test && pnpm build && pnpm e2e",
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

function buildMoonRootPackageJson(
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
      dev: "moon run :dev",
      build: "moon run :build",
      typecheck: "moon run :typecheck",
      lint: "moon run :lint",
      format: "moon run :format",
      "format:check": "moon run :format-check",
      test: "moon run :test",
      "test:changed": "moon run :test-changed --affected",
      e2e: "moon run :e2e",
      "verify:fast": "moon run :verify-fast",
      verify: "moon run :format-check :typecheck :lint :knip :test :build",
    },
    devDependencies: {
      "@moonrepo/cli": "catalog:",
      "@shadcn/lint": "catalog:",
      knip: "catalog:",
      lefthook: "catalog:",
      oxfmt: "catalog:",
      oxlint: "catalog:",
      "oxlint-tsgolint": "catalog:",
      typescript: "catalog:",
    },
  };
}

function buildMoonToolchainsYaml(
  opts: ScaffoldOptions,
  nodeVersion: string,
  pnpmVersion: string,
  rustVersion: string,
): string {
  const sections: string[] = [
    "# yaml-language-server: $schema=./cache/schemas/toolchains.json",
    "$schema: './cache/schemas/toolchains.json'",
  ];

  if (opts.stacks.includes("nextjs")) {
    sections.push(
      [
        "javascript:",
        "  packageManager: 'pnpm'",
        "  dedupeOnLockfileChange: true",
        "  inferTasksFromScripts: false",
        "  syncPackageManagerField: true",
        "",
        "node:",
        `  version: '${nodeVersion.replace(/^v/, "")}'`,
        "",
        "pnpm:",
        `  version: '${pnpmVersion}'`,
      ].join("\n"),
    );
  }

  if (opts.stacks.includes("rust")) {
    sections.push(
      [
        "rust:",
        `  version: '${rustVersion}'`,
        "  syncToolchainConfig: true",
        "  addMsrvConstraint: true",
        "  components:",
        "    - 'rustfmt'",
        "    - 'clippy'",
      ].join("\n"),
    );
  }

  if (opts.stacks.includes("go")) {
    sections.push(
      [
        "go:",
        "  workspaces: true",
        "  inferRelationshipsFromTests: true",
      ].join("\n"),
    );
  }

  return `${sections.join("\n\n")}\n`;
}

function buildPrototools(
  opts: ScaffoldOptions,
  moonVersion: string,
  nodeVersion: string,
  pnpmVersion: string,
  rustVersion: string,
): string {
  const lines = [`moon = "${moonVersion}"`];
  if (opts.stacks.includes("nextjs")) {
    lines.push(`node = "${nodeVersion.replace(/^v/, "")}"`);
    lines.push(`pnpm = "${pnpmVersion}"`);
  }
  if (opts.stacks.includes("rust")) {
    lines.push(`rust = "${rustVersion}"`);
  }
  return `${lines.join("\n")}\n`;
}

function buildRustLintsBlock(tablePrefix: "lints" | "workspace.lints"): string {
  return [
    `[${tablePrefix}.rust]`,
    'unsafe_code = "forbid"',
    'unsafe_op_in_unsafe_fn = "deny"',
    "",
    `[${tablePrefix}.clippy]`,
    'mod_module_files = "deny"',
    'unwrap_used = "deny"',
    'dbg_macro = "deny"',
    'todo = "deny"',
    'print_stdout = "deny"',
    'print_stderr = "deny"',
  ].join("\n");
}

function buildRustCrateCargoToml(
  crateName: string,
  rustVersion: string,
  edition: string,
  baseline: BaselineFile,
  inWorkspace: boolean,
): string {
  const msrv = rustVersion.split(".").slice(0, 2).join(".");
  const deps = [
    `anyhow = "${crateMajorMinor(baseline, "anyhow", "1")}"`,
    `axum = { version = "${crateMajorMinor(baseline, "axum", "0.8")}", features = ["macros"] }`,
    `bon = "${crateMajorMinor(baseline, "bon", "3")}"`,
    `jiff = { version = "${crateMajorMinor(baseline, "jiff", "1")}", features = ["serde"] }`,
    `jiff-sqlx = { version = "${crateMajorMinor(baseline, "jiff-sqlx", "1")}", features = ["postgres"] }`,
    `moka = { version = "${crateMajorMinor(baseline, "moka", "0.12")}", features = ["future"] }`,
    `secrecy = "${crateMajorMinor(baseline, "secrecy", "0.10")}"`,
    `serde = { version = "${crateMajorMinor(baseline, "serde", "1")}", features = ["derive"] }`,
    `serde_json = "${crateMajorMinor(baseline, "serde_json", "1")}"`,
    `sqlx = { version = "${crateMajorMinor(baseline, "sqlx", "0.9")}", default-features = false, features = ["runtime-tokio", "tls-rustls", "postgres", "migrate", "macros", "uuid"] }`,
    `thiserror = "${crateMajorMinor(baseline, "thiserror", "2")}"`,
    `tokio = { version = "${crateMajorMinor(baseline, "tokio", "1")}", features = ["macros", "net", "rt-multi-thread", "signal"] }`,
    `tower-http = { version = "${crateMajorMinor(baseline, "tower-http", "0.7")}", features = ["catch-panic", "compression-gzip", "cors", "request-id", "timeout", "trace"] }`,
    `tracing = "${crateMajorMinor(baseline, "tracing", "0.1")}"`,
    `tracing-subscriber = { version = "${crateMajorMinor(baseline, "tracing-subscriber", "0.3")}", features = ["env-filter", "json"] }`,
    `utoipa = { version = "${crateMajorMinor(baseline, "utoipa", "6")}", features = ["axum_extras", "uuid"] }`,
    `utoipa-axum = "${crateMajorMinor(baseline, "utoipa-axum", "0.3")}"`,
    `utoipa-scalar = { version = "${crateMajorMinor(baseline, "utoipa-scalar", "0.4")}", features = ["axum"] }`,
    `uuid = { version = "${crateMajorMinor(baseline, "uuid", "1")}", features = ["serde", "v7"] }`,
  ];

  const devDeps = [
    'http-body-util = "0.1"',
    `testcontainers-modules = { version = "${crateMajorMinor(baseline, "testcontainers-modules", "0.16")}", features = ["postgres"] }`,
    `tower = { version = "${crateMajorMinor(baseline, "tower", "0.5")}", features = ["util"] }`,
  ];

  const lintsSection = inWorkspace ? "[lints]\nworkspace = true" : buildRustLintsBlock("lints");

  return [
    "[package]",
    `name = "${crateName}"`,
    'version = "0.1.0"',
    `edition = "${edition}"`,
    `rust-version = "${msrv}"`,
    "publish = false",
    "",
    "[dependencies]",
    ...deps,
    "",
    "[dev-dependencies]",
    ...devDeps,
    "",
    lintsSection,
    "",
  ].join("\n");
}

function buildRootCargoWorkspaceToml(): string {
  return [
    "[workspace]",
    'resolver = "3"',
    'members = ["services/api"]',
    "",
    buildRustLintsBlock("workspace.lints"),
    "",
  ].join("\n");
}

function buildRustToolchainToml(rustVersion: string): string {
  return [
    "[toolchain]",
    `channel = "${rustVersion}"`,
    'components = ["rustfmt", "clippy"]',
    "",
  ].join("\n");
}

function composeAgentsMd(opts: ScaffoldOptions, nextjsTemplate: string): string {
  const hasNext = opts.stacks.includes("nextjs");
  const hasRust = opts.stacks.includes("rust");
  const hasMoon = opts.topology === "monorepo";

  if (hasNext && !hasRust && !hasMoon && !opts.terraform) {
    return nextjsTemplate.replaceAll("Mold v1.3", "Mold v2.0");
  }

  const stackLabels = [
    ...(hasMoon ? ["Moon monorepo"] : []),
    ...(hasNext ? ["Next.js App Router + TypeScript"] : []),
    ...(hasRust ? ["Rust (Axum + SQLx + Tokio + Utoipa + Jiff + Moka + Bon)"] : []),
    ...(opts.terraform ? ["GCP Terraform (setup + teardown)"] : []),
  ];

  const sections: string[] = [
    `# Project Guidelines (Mold v2.0)`,
    "",
    `This project follows **Mold v2.0** standards (${stackLabels.join(" · ")}).`,
  ];

  if (hasMoon) {
    sections.push(
      "",
      "## Monorepo Orchestration (Moon)",
      "- Task runner: **Moon** (`.moon/workspace.yml`, `.moon/toolchains.yml`, `.moon/tasks/*.yml`). Never introduce Turborepo.",
      "- Fast inner loop: `moon run :verify-fast --affected`",
      "- Full verification: `moon run :verify-fast` and `moon run :build :test`",
      "- Inspect resolved config: `moon project <id> --json`, `moon task <project>:<task> --json`, `moon query affected`",
      "- Optional workspace MCP: `moon mcp` (stateless MCP `2026-07-28`; project skill `debug-task` handles task/cache diagnostics).",
      "- Respect `.moon/workspace.yml` tag boundaries (`frontend`, `backend`, `infra`).",
    );
  }

  if (hasNext) {
    const body = nextjsTemplate
      .replace(/^# Project Guidelines.*\n+This project follows.*\n+/m, "")
      .replaceAll("Mold v1.3", "Mold v2.0");
    sections.push("", body.trim());
  }

  if (hasRust) {
    sections.push(
      "",
      "## Rust Backend Standards",
      "- **Edition & layout:** Latest Rust edition (`2024`). Use **named module files** (`src/routes.rs` + `src/routes/health.rs`) — `mod.rs` is banned via `clippy::mod_module_files = \"deny\"`.",
      "- **Commands:**",
      hasMoon
        ? "  - Fast check: `moon run api:verify-fast` (`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --lib --bins`)"
        : "  - Fast check: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --lib --bins`",
      hasMoon
        ? "  - Full test suite (with Testcontainers Postgres): `moon run api:test`"
        : "  - Full test suite (with Testcontainers Postgres): `cargo test --all-targets`",
      "- **Curated crate stack:** `axum`, `tokio`, `sqlx` (`tls-rustls` + `postgres`), `jiff` + `jiff-sqlx` (never `chrono` or `time`), `utoipa` + `utoipa-axum` + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json`; use `#[schema(value_type = String, format = DateTime)]` for `jiff 1.x` until `utoipa` adds `jiff_1`), `moka::future::Cache`, `bon::Builder` / `#[bon::bon]`, `thiserror` (domain/API errors), `anyhow` (startup context), `tracing`, `secrecy`.",
      "- **Lint & safety hygiene:** Zero `unwrap()` outside tests, zero `print!`/`dbg!`/`todo!` in app code, `unsafe_code = \"forbid\"`. Use `#[expect(clippy::..., reason = \"...\")]` only for justified exceptions. Reuse global `rust-best-practices` and `rust-review` skills.",
      "- **Testing:** Prefer real PostgreSQL via `testcontainers-modules` (`Postgres`) + `sqlx::migrate!()` in `tests/` over mocked SQL.",
    );
  }

  if (opts.terraform) {
    sections.push(
      "",
      "## GCP Terraform (`infra/gcp/`)",
      "- Follow global `terraform-style-guide`, `terraform-test`, and `gcloud` skills (validate any `gcloud` CLI command with `gcloud help <leaf_command>` first).",
      "- Offline unit tests: `terraform init -backend=false && terraform validate && terraform test` (uses `mock_provider \"google\" {}` — zero GCP credentials needed).",
      "- **Setup & Teardown:** Use `infra/gcp/scripts/setup.sh` (plan + explicit confirmation) and `infra/gcp/scripts/teardown.sh` (two-phase: unlock `deletion_protection=false`, plan destroy, confirm, verify empty state).",
      "- **Guardrails:** Never commit `*.tfstate*`, `*.tfplan`, or real `terraform.tfvars`. Always keep `disable_on_destroy = false` on `google_project_service`. Never run `terraform apply` or `teardown.sh` without explicit user approval.",
    );
  }

  if (!hasNext) {
    sections.push(
      "",
      "## Ask vs. Decide",
      "- **Decide autonomously:** Changes within task scope, focused unit/Testcontainers tests, running format/clippy/validate/mock tests, local refactors.",
      "- **Ask first:** New crates/dependencies, destructive SQL migrations, breaking OpenAPI changes, `terraform apply` / `teardown.sh`, or weakening test assertions.",
    );
  }

  return `${sections.join("\n")}\n`;
}

export async function scaffoldProject(opts: ScaffoldOptions): Promise<{
  readonly written: readonly string[];
  readonly skipped: readonly string[];
  readonly skillCommands: readonly string[];
  readonly reusedGlobalSkills: readonly string[];
}> {
  const baseline = JSON.parse(await readFile(join(moldRoot, "baseline.json"), "utf8")) as BaselineFile;
  const nodeMajor = detectNodeMajor(baseline.nodeLts?.major ?? 26);
  const nodeVersion = baseline.nodeLts?.version ?? `${nodeMajor}.0.0`;
  const pnpmVersion = detectPnpmVersion(baseline.packages?.["pnpm"]?.versions?.["latest"] ?? "12.30.1");
  const moonVersion = baseline.packages?.["@moonrepo/cli"]?.versions?.["latest"] ?? "2.6.10";
  const rustVersion = detectRustVersion(baseline.rustStable?.version ?? "1.100.1");
  const rustEdition = baseline.rustStable?.edition ?? "2024";
  const tfVersion = baseline.terraform?.version ?? "1.17.3";
  const tfMinor = tfVersion.split(".").slice(0, 2).join(".");
  const googleMajor = (baseline.terraform?.providers?.["hashicorp/google"] ?? "8.12.0").split(".")[0] ?? "8";

  const hasNext = opts.stacks.includes("nextjs");
  const hasRust = opts.stacks.includes("rust");
  const hasGo = opts.stacks.includes("go");
  const isMonorepo = opts.topology === "monorepo";

  const root = opts.targetDir;
  const appRoot = isMonorepo ? join(root, "apps", "web") : root;
  const rustRoot = isMonorepo ? join(root, "services", "api") : root;
  const rustCrateName = isMonorepo ? `${opts.projectName}-api` : opts.projectName;
  const rustCrateIdent = rustCrateName.replaceAll("-", "_");
  const stylesheetPath = isMonorepo ? "apps/web/src/app/globals.css" : "src/app/globals.css";

  const replacements: Record<string, string> = {
    __PROJECT_NAME__: opts.projectName,
    __STYLESHEET_PATH__: stylesheetPath,
    __CRATE_NAME__: rustCrateName,
    __CRATE_IDENT__: rustCrateIdent,
    __RUST_VERSION__: rustVersion,
    __TF_MINOR__: tfMinor,
    __GOOGLE_MAJOR__: googleMajor,
  };

  const written: string[] = [];
  const skipped: string[] = [];

  // 1. Universal root harness files
  await copyFrom(initTemplatesDir, "gitignore.tmpl", join(root, ".gitignore"), replacements, opts.force, written, skipped);
  const nextjsAgentsTemplate = await readFile(join(initTemplatesDir, "AGENTS.md.tmpl"), "utf8");
  await writeRendered(join(root, "AGENTS.md"), composeAgentsMd(opts, nextjsAgentsTemplate), opts.force, written, skipped);
  await copyFrom(initTemplatesDir, "hooks.json.tmpl", join(root, ".agents", "hooks.json"), replacements, opts.force, written, skipped);
  await copyFrom(initTemplatesDir, "hooks/post-edit.ts", join(root, ".agents", "hooks", "post-edit.ts"), replacements, opts.force, written, skipped);
  await copyFrom(initTemplatesDir, "hooks/on-stop.ts", join(root, ".agents", "hooks", "on-stop.ts"), replacements, opts.force, written, skipped);

  // 2. Moon monorepo configuration (replaces Turborepo completely)
  if (isMonorepo) {
    await copyFrom(initTemplatesDir, "moon/workspace.yml.tmpl", join(root, ".moon", "workspace.yml"), replacements, opts.force, written, skipped);
    await writeRendered(
      join(root, ".moon", "toolchains.yml"),
      buildMoonToolchainsYaml(opts, nodeVersion, pnpmVersion, rustVersion),
      opts.force,
      written,
      skipped,
    );
    await writeRendered(
      join(root, ".prototools"),
      buildPrototools(opts, moonVersion, nodeVersion, pnpmVersion, rustVersion),
      opts.force,
      written,
      skipped,
    );
    await copyFrom(initTemplatesDir, "moon/dockerignore.tmpl", join(root, ".dockerignore"), replacements, opts.force, written, skipped);

    if (hasNext) {
      await copyFrom(initTemplatesDir, "moon/tasks-typescript.yml.tmpl", join(root, ".moon", "tasks", "typescript.yml"), replacements, opts.force, written, skipped);
      await copyFrom(initTemplatesDir, "moon/tasks-nextjs.yml.tmpl", join(root, ".moon", "tasks", "tag-nextjs.yml"), replacements, opts.force, written, skipped);
    }
    if (hasRust) {
      await copyFrom(initTemplatesDir, "moon/tasks-rust.yml.tmpl", join(root, ".moon", "tasks", "rust.yml"), replacements, opts.force, written, skipped);
    }
    if (hasGo) {
      await copyFrom(initTemplatesDir, "moon/tasks-go.yml.tmpl", join(root, ".moon", "tasks", "go.yml"), replacements, opts.force, written, skipped);
    }
    if (opts.terraform) {
      await copyFrom(initTemplatesDir, "moon/tasks-terraform.yml.tmpl", join(root, ".moon", "tasks", "tag-terraform.yml"), replacements, opts.force, written, skipped);
    }
  }

  // 3. Next.js + TypeScript stack (only when nextjs is selected)
  if (hasNext) {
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
      oxfmt: pkgVersionSpec(baseline, "oxfmt", "0.83.0"),
      oxlint: pkgVersionSpec(baseline, "oxlint", "1.98.0"),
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

    if (isMonorepo) {
      catalog["@moonrepo/cli"] = pkgVersionSpec(baseline, "@moonrepo/cli", moonVersion);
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

    await writeRendered(join(root, ".nvmrc"), `${nodeMajor}\n`, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "oxlintrc.json.tmpl", join(root, ".oxlintrc.json"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "oxfmt.config.ts.tmpl", join(root, "oxfmt.config.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "knip.json.tmpl", join(root, "knip.json"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "lefthook.yml.tmpl", join(root, "lefthook.yml"), replacements, opts.force, written, skipped);
    await writeRendered(join(root, "pnpm-workspace.yaml"), buildPnpmWorkspaceYaml(opts, catalog), opts.force, written, skipped);

    if (isMonorepo) {
      await copyFrom(initTemplatesDir, "tsconfig.base.json.tmpl", join(root, "tsconfig.base.json"), replacements, opts.force, written, skipped);
      await writeRendered(
        join(root, "package.json"),
        `${JSON.stringify(buildMoonRootPackageJson(opts, nodeMajor, pnpmVersion), null, 2)}\n`,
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
      await writeRendered(
        join(appRoot, "moon.yml"),
        [
          "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json",
          "$schema: '../../.moon/cache/schemas/project.json'",
          "",
          "language: 'typescript'",
          "layer: 'application'",
          "stack: 'frontend'",
          "tags:",
          "  - 'frontend'",
          "  - 'nextjs'",
          "",
        ].join("\n"),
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

    await copyFrom(initTemplatesDir, "tsconfig.json.tmpl", join(appRoot, "tsconfig.json"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "next.config.ts.tmpl", join(appRoot, "next.config.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "postcss.config.mjs.tmpl", join(appRoot, "postcss.config.mjs"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "vitest.config.ts.tmpl", join(appRoot, "vitest.config.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "playwright.config.ts.tmpl", join(appRoot, "playwright.config.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "e2e-home.spec.ts.tmpl", join(appRoot, "e2e", "home.spec.ts"), replacements, opts.force, written, skipped);

    const srcDir = join(appRoot, "src");
    await copyFrom(initTemplatesDir, "globals.css.tmpl", join(srcDir, "app", "globals.css"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/app-layout.tsx", join(srcDir, "app", "layout.tsx"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/app-page.tsx", join(srcDir, "app", "page.tsx"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/env.d.ts", join(srcDir, "env", "env.d.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/env-server.ts", join(srcDir, "env", "server.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/env-client.ts", join(srcDir, "env", "client.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/cn.ts", join(srcDir, "lib", "cn.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/result.ts", join(srcDir, "lib", "result.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/result.test.ts", join(srcDir, "lib", "result.test.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/safe-action.ts", join(srcDir, "lib", "safe-action.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/form.ts", join(srcDir, "lib", "form.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/form.test.ts", join(srcDir, "lib", "form.test.ts"), replacements, opts.force, written, skipped);
    await copyFrom(initTemplatesDir, "src-starters/hooks-index.ts", join(srcDir, "lib", "hooks", "index.ts"), replacements, opts.force, written, skipped);

    if (!opts.minimal) {
      await copyFrom(initTemplatesDir, "src-starters/ui/button.tsx", join(srcDir, "components", "ui", "button.tsx"), replacements, opts.force, written, skipped);
      await copyFrom(initTemplatesDir, "src-starters/ui/text-field.tsx", join(srcDir, "components", "ui", "text-field.tsx"), replacements, opts.force, written, skipped);
      await copyFrom(initTemplatesDir, "src-starters/ui/form/form-text-field.tsx", join(srcDir, "components", "ui", "form", "form-text-field.tsx"), replacements, opts.force, written, skipped);
    }
  }

  // 4. Rust Axum backend stack (only when rust is selected)
  if (hasRust) {
    await writeRendered(join(root, "rust-toolchain.toml"), buildRustToolchainToml(rustVersion), opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "clippy.toml", join(root, "clippy.toml"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "deny.toml", join(root, "deny.toml"), replacements, opts.force, written, skipped);

    if (isMonorepo) {
      await writeRendered(join(root, "Cargo.toml"), buildRootCargoWorkspaceToml(), opts.force, written, skipped);
      await writeRendered(
        join(rustRoot, "moon.yml"),
        [
          "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json",
          "$schema: '../../.moon/cache/schemas/project.json'",
          "",
          "language: 'rust'",
          "layer: 'application'",
          "stack: 'backend'",
          "tags:",
          "  - 'backend'",
          "  - 'rust'",
          "",
          "tasks:",
          "  dev:",
          "    command: 'cargo run'",
          "    preset: 'server'",
          "",
        ].join("\n"),
        opts.force,
        written,
        skipped,
      );
    } else {
      await copyFrom(rustTemplatesDir, "githooks/pre-commit", join(root, ".githooks", "pre-commit"), replacements, opts.force, written, skipped, true);
      await copyFrom(rustTemplatesDir, "githooks/pre-push", join(root, ".githooks", "pre-push"), replacements, opts.force, written, skipped, true);
    }

    await writeRendered(
      join(rustRoot, "Cargo.toml"),
      buildRustCrateCargoToml(rustCrateName, rustVersion, rustEdition, baseline, isMonorepo),
      opts.force,
      written,
      skipped,
    );
    await copyFrom(rustTemplatesDir, "Dockerfile.tmpl", join(rustRoot, "Dockerfile"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "migrations/0001_init.sql", join(rustRoot, "migrations", "0001_init.sql"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/main.rs.tmpl", join(rustRoot, "src", "main.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/lib.rs.tmpl", join(rustRoot, "src", "lib.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/config.rs.tmpl", join(rustRoot, "src", "config.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/error.rs.tmpl", join(rustRoot, "src", "error.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/openapi.rs.tmpl", join(rustRoot, "src", "openapi.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/state.rs.tmpl", join(rustRoot, "src", "state.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/domain.rs.tmpl", join(rustRoot, "src", "domain.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/domain/item.rs.tmpl", join(rustRoot, "src", "domain", "item.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/routes.rs.tmpl", join(rustRoot, "src", "routes.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/routes/health.rs.tmpl", join(rustRoot, "src", "routes", "health.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "src/routes/items.rs.tmpl", join(rustRoot, "src", "routes", "items.rs"), replacements, opts.force, written, skipped);
    await copyFrom(rustTemplatesDir, "tests/api_postgres.rs.tmpl", join(rustRoot, "tests", "api_postgres.rs"), replacements, opts.force, written, skipped);
  }

  // 5. GCP Terraform infrastructure (only when --terraform is enabled)
  if (opts.terraform) {
    const tfRoot = join(root, "infra", "gcp");
    await copyFrom(tfTemplatesDir, "terraform.tf.tmpl", join(tfRoot, "terraform.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "providers.tf.tmpl", join(tfRoot, "providers.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "variables.tf.tmpl", join(tfRoot, "variables.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "locals.tf.tmpl", join(tfRoot, "locals.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "main.tf.tmpl", join(tfRoot, "main.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "outputs.tf.tmpl", join(tfRoot, "outputs.tf"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "terraform.tfvars.example.tmpl", join(tfRoot, "terraform.tfvars.example"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "scripts/setup.sh", join(tfRoot, "scripts", "setup.sh"), replacements, opts.force, written, skipped, true);
    await copyFrom(tfTemplatesDir, "scripts/teardown.sh", join(tfRoot, "scripts", "teardown.sh"), replacements, opts.force, written, skipped, true);
    await copyFrom(tfTemplatesDir, "tests/defaults_unit_test.tftest.hcl", join(tfRoot, "tests", "defaults_unit_test.tftest.hcl"), replacements, opts.force, written, skipped);
    await copyFrom(tfTemplatesDir, "tests/validation_unit_test.tftest.hcl", join(tfRoot, "tests", "validation_unit_test.tftest.hcl"), replacements, opts.force, written, skipped);

    if (isMonorepo) {
      await writeRendered(
        join(tfRoot, "moon.yml"),
        [
          "# yaml-language-server: $schema=../../.moon/cache/schemas/project.json",
          "$schema: '../../.moon/cache/schemas/project.json'",
          "",
          "language: 'other'",
          "layer: 'configuration'",
          "stack: 'infrastructure'",
          "tags:",
          "  - 'infra'",
          "  - 'terraform'",
          "toolchains:",
          "  default: 'system'",
          "",
        ].join("\n"),
        opts.force,
        written,
        skipped,
      );
    }
  }

  // 6. Compute non-overlapping project skill install commands (global-skill aware)
  const skillsReport = await scanSkills();
  const globalSet = new Set(skillsReport.globalSkills.map((s) => s.name));
  const skillCommands: string[] = [];
  const reusedGlobalSkills: string[] = [];

  if (isMonorepo && !globalSet.has("debug-task")) {
    const runner = hasNext ? "pnpm dlx" : "npx";
    skillCommands.push(`${runner} skills add moonrepo/moon --skill debug-task -p -y`);
  } else if (isMonorepo) {
    reusedGlobalSkills.push("debug-task");
  }

  if (hasNext) {
    const nextSkillCandidates: Array<{ readonly key: string; readonly cmd: string }> = [
      { key: "react-aria", cmd: "pnpm dlx skills add https://react-aria.adobe.com -p -y" },
      {
        key: "next-safe-action",
        cmd: "pnpm dlx skills add next-safe-action/skills -p --exclude safe-action-forms -y",
      },
      { key: "es-toolkit", cmd: "pnpm dlx skills add toss/es-toolkit -p -y" },
    ];
    for (const candidate of nextSkillCandidates) {
      if (globalSet.has(candidate.key)) {
        reusedGlobalSkills.push(candidate.key);
      } else {
        skillCommands.push(candidate.cmd);
      }
    }
    if (opts.auth && !globalSet.has("better-auth")) {
      skillCommands.push("pnpm dlx skills add better-auth/skills -p -y");
    }
    if (opts.drizzle) {
      skillCommands.push("pnpm approve drizzle-kit");
    }
  }

  if (hasRust) {
    for (const name of ["rust-best-practices", "rust-review", "postgres", "docker-build-strategies"]) {
      if (globalSet.has(name)) reusedGlobalSkills.push(name);
    }
  }
  if (opts.terraform) {
    for (const name of ["terraform-style-guide", "terraform-test", "refactor-module", "gcloud"]) {
      if (globalSet.has(name)) reusedGlobalSkills.push(name);
    }
  }

  if (opts.install && hasNext) {
    execFileSync("pnpm", ["install"], { cwd: root, stdio: "inherit" });
  }
  if (opts.installSkills) {
    for (const cmd of skillCommands) {
      const [bin, ...cmdArgs] = cmd.split(" ");
      if (bin) execFileSync(bin, cmdArgs, { cwd: root, stdio: "inherit" });
    }
  }

  return {
    written,
    skipped,
    skillCommands,
    reusedGlobalSkills: [...new Set(reusedGlobalSkills)].sort(),
  };
}

function isDirectRun(metaUrl: string): boolean {
  const entry = process.argv[1];
  if (!entry) return false;
  try {
    return realpathSync(fileURLToPath(metaUrl)) === realpathSync(entry);
  } catch {
    return fileURLToPath(metaUrl) === resolve(entry);
  }
}

if (isDirectRun(import.meta.url)) {
  const opts = parseArgs(process.argv.slice(2));
  const result = await scaffoldProject(opts);
  console.log(
    `Scaffolded Mold v2.0 project "${opts.projectName}" (${opts.topology} | stacks: ${opts.stacks.join(",")}${opts.terraform ? " + terraform" : ""}) into ${opts.targetDir}`,
  );
  console.log(`- Files written: ${result.written.length}`);
  if (result.skipped.length > 0) {
    console.log(`- Files skipped (already exist; pass --force to overwrite): ${result.skipped.length}`);
  }
  if (result.reusedGlobalSkills.length > 0) {
    console.log(`- Reused global skills (not duplicated): ${result.reusedGlobalSkills.join(", ")}`);
  }
  if (result.skillCommands.length > 0 && !opts.installSkills) {
    console.log("- Project skill commands to run next (or re-run with --skills):");
    for (const cmd of result.skillCommands) console.log(`    ${cmd}`);
  }
}
