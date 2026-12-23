import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { auditProject } from "./audit-project.ts";
import { scaffoldProject } from "./scaffold.ts";

const __dirname = dirname(fileURLToPath(import.meta.url));
const moldRoot = dirname(__dirname);
const keepTemp = process.argv.includes("--keep");

function runStep(label: string, cmd: string, args: string[], cwd: string): void {
  console.log(`\n==> ${label}: ${cmd} ${args.join(" ")}`);
  execFileSync(cmd, args, { cwd, stdio: "inherit" });
}

function assertCleanAudit(label: string, projectDir: string): Promise<void> {
  return auditProject(projectDir).then((audit) => {
    console.log(
      `\n==> audit-project.ts (${label}): ${audit.counts.critical} critical, ${audit.counts.recommended} recommended, ${audit.counts.hygiene} hygiene`,
    );
    if (audit.counts.critical > 0 || audit.counts.recommended > 0) {
      console.error(JSON.stringify(audit.findings, null, 2));
      throw new Error(`Smoke-tested Mold scaffold (${label}) failed audit-project.ts!`);
    }
  });
}

function testHooks(projectDir: string): void {
  console.log("\n==> Testing Antigravity lifecycle hooks (post-edit.ts & on-stop.ts)");
  const hooksDir = join(projectDir, ".agents");
  const artifactDir = join(projectDir, ".tmp-artifacts");
  const convId = "smoke-test-conv";

  // 1. Clean Q&A turn (no edits) -> on-stop.ts must return {} immediately without running verify:fast
  const cleanOut = execFileSync("node", ["./hooks/on-stop.ts"], {
    cwd: hooksDir,
    encoding: "utf8",
    input: JSON.stringify({
      conversationId: convId,
      artifactDirectoryPath: artifactDir,
      cwd: projectDir,
      terminationReason: "NO_TOOL_CALL",
      continuationActive: false,
    }),
  });
  if (cleanOut.trim() !== "{}") {
    throw new Error(`Expected clean Q&A on-stop.ts output "{}", got: ${cleanOut}`);
  }

  // 2. Failed edit_file -> post-edit.ts must NOT mark dirty
  execFileSync("node", ["./hooks/post-edit.ts"], {
    cwd: hooksDir,
    encoding: "utf8",
    input: JSON.stringify({
      conversationId: convId,
      artifactDirectoryPath: artifactDir,
      error: "Target not found",
      toolCall: { args: { Path: join(projectDir, "src", "lib", "result.ts") } },
    }),
  });

  // 3. Successful edit_file -> post-edit.ts marks dirty, then on-stop.ts runs format + verify:fast and returns {}
  execFileSync("node", ["./hooks/post-edit.ts"], {
    cwd: hooksDir,
    encoding: "utf8",
    input: JSON.stringify({
      conversationId: convId,
      artifactDirectoryPath: artifactDir,
      toolCall: { args: { Path: join(projectDir, "src", "lib", "result.ts") } },
    }),
  });

  const dirtyOut = execFileSync("node", ["./hooks/on-stop.ts"], {
    cwd: hooksDir,
    encoding: "utf8",
    input: JSON.stringify({
      conversationId: convId,
      artifactDirectoryPath: artifactDir,
      cwd: projectDir,
      terminationReason: "NO_TOOL_CALL",
      continuationActive: false,
    }),
  });
  if (dirtyOut.trim() !== "{}") {
    throw new Error(`Expected dirty-turn passing on-stop.ts output "{}", got: ${dirtyOut}`);
  }
  console.log("Hooks verified: Q&A turn skipped verify:fast; dirty edit turn ran format + verify:fast cleanly.");
}

const tempDirs: string[] = [];
let succeeded = false;

try {
  // === 1. Standalone Next.js ===
  const nextDir = await mkdtemp(join(tmpdir(), "mold-smoke-next-"));
  tempDirs.push(nextDir);
  console.log(`\n[1/3] Scaffolding standalone Next.js into ${nextDir} ...`);
  await scaffoldProject({
    targetDir: nextDir,
    projectName: "mold-smoke-next",
    topology: "single",
    stacks: ["nextjs"],
    terraform: false,
    drizzle: false,
    auth: false,
    query: false,
    minimal: false,
    force: true,
    install: false,
    installSkills: false,
  });

  if (existsSync(join(nextDir, ".moon")) || existsSync(join(nextDir, "Cargo.toml")) || existsSync(join(nextDir, "turbo.json"))) {
    throw new Error("Standalone Next.js scaffold must not include .moon, Cargo.toml, or turbo.json.");
  }

  runStep("Install dependencies (minimumReleaseAge: 1440)", "pnpm", ["install"], nextDir);
  runStep("Format with oxfmt", "pnpm", ["format"], nextDir);
  runStep("Format check", "pnpm", ["format:check"], nextDir);
  runStep("Typecheck (tsc --noEmit)", "pnpm", ["typecheck"], nextDir);
  runStep("Lint (oxlint --type-aware --deny-warnings)", "pnpm", ["lint"], nextDir);
  runStep("Dead-code gate (knip)", "pnpm", ["exec", "knip"], nextDir);
  runStep("Unit tests (vitest)", "pnpm", ["test"], nextDir);
  runStep("Fast verification loop", "pnpm", ["verify:fast"], nextDir);
  runStep("Production build (next build)", "pnpm", ["build"], nextDir);
  testHooks(nextDir);
  await assertCleanAudit("standalone-nextjs", nextDir);

  // Symlink CLI regression check
  const symlinkDir = await mkdtemp(join(tmpdir(), "mold-symlink-"));
  tempDirs.push(symlinkDir);
  const linkedMold = join(symlinkDir, "mold");
  await symlink(moldRoot, linkedMold);
  const symlinkAuditOut = execFileSync("node", [join(linkedMold, "scripts", "audit-project.ts"), "--project", nextDir, "--json"], {
    encoding: "utf8",
  });
  const parsedSymlinkAudit = JSON.parse(symlinkAuditOut) as { counts?: { critical?: number; recommended?: number } };
  if (parsedSymlinkAudit.counts?.critical !== 0 || parsedSymlinkAudit.counts?.recommended !== 0) {
    throw new Error(`Symlinked audit-project.ts returned unexpected counts: ${symlinkAuditOut}`);
  }
  console.log("Symlinked CLI execution verified.");

  // === 2. Standalone Rust + GCP Terraform (zero Node/pnpm/Next.js/Moon) ===
  const rustDir = await mkdtemp(join(tmpdir(), "mold-smoke-rust-"));
  tempDirs.push(rustDir);
  console.log(`\n[2/3] Scaffolding standalone Rust + GCP Terraform into ${rustDir} ...`);
  await scaffoldProject({
    targetDir: rustDir,
    projectName: "mold-smoke-rust",
    topology: "single",
    stacks: ["rust"],
    terraform: true,
    drizzle: false,
    auth: false,
    query: false,
    minimal: false,
    force: true,
    install: false,
    installSkills: false,
  });

  if (existsSync(join(rustDir, "package.json")) || existsSync(join(rustDir, ".moon")) || existsSync(join(rustDir, "pnpm-workspace.yaml"))) {
    throw new Error("Standalone Rust scaffold must not include package.json, pnpm-workspace.yaml, or .moon.");
  }

  runStep("Rust format check", "cargo", ["fmt", "--all", "--", "--check"], rustDir);
  runStep("Rust clippy (-D warnings, mod_module_files)", "cargo", ["clippy", "--all-targets", "--all-features", "--", "-D", "warnings"], rustDir);
  runStep("Rust unit tests", "cargo", ["test", "--lib", "--bins"], rustDir);

  const tfDir = join(rustDir, "infra", "gcp");
  runStep("Terraform fmt check", "terraform", ["fmt", "-check", "-recursive"], tfDir);
  runStep("Terraform init (backend=false)", "terraform", ["init", "-backend=false", "-input=false"], tfDir);
  runStep("Terraform validate", "terraform", ["validate"], tfDir);
  runStep("Terraform mock unit tests", "terraform", ["test"], tfDir);
  await assertCleanAudit("standalone-rust-terraform", rustDir);

  // === 3. Moon Polyglot Monorepo (Next.js + Rust + GCP Terraform) ===
  const monoDir = await mkdtemp(join(tmpdir(), "mold-smoke-moon-"));
  tempDirs.push(monoDir);
  console.log(`\n[3/3] Scaffolding Moon polyglot monorepo into ${monoDir} ...`);
  await scaffoldProject({
    targetDir: monoDir,
    projectName: "mold-smoke-mono",
    topology: "monorepo",
    stacks: ["nextjs", "rust"],
    terraform: true,
    drizzle: false,
    auth: false,
    query: false,
    minimal: false,
    force: true,
    install: false,
    installSkills: false,
  });

  if (existsSync(join(monoDir, "turbo.json"))) {
    throw new Error("Moon monorepo scaffold must not include turbo.json.");
  }

  runStep("Init git repo for Moon VCS", "git", ["init", "-b", "main"], monoDir);
  runStep("Install workspace JS deps + @moonrepo/cli", "pnpm", ["install"], monoDir);

  const moonBin = join(monoDir, "node_modules", ".bin", "moon");
  const projectsJson = execFileSync(moonBin, ["projects", "--json"], { cwd: monoDir, encoding: "utf8" });
  const parsedProjects = JSON.parse(projectsJson) as
    | Array<{ id?: string }>
    | { projects?: Array<{ id?: string }> };
  const projectList = Array.isArray(parsedProjects) ? parsedProjects : (parsedProjects.projects ?? []);
  const projectIds = projectList.map((p) => p.id).filter(Boolean);
  console.log(`Moon discovered projects: ${projectIds.join(", ")}`);
  for (const expected of ["web", "api", "gcp"]) {
    if (!projectIds.includes(expected)) {
      throw new Error(`Moon failed to discover expected project "${expected}". Found: ${projectIds.join(", ")}`);
    }
  }

  runStep("Moon resolve web:verify-fast", moonBin, ["task", "web:verify-fast", "--json"], monoDir);
  runStep("Moon resolve api:verify-fast", moonBin, ["task", "api:verify-fast", "--json"], monoDir);
  runStep("Moon resolve gcp:verify-fast", moonBin, ["task", "gcp:verify-fast", "--json"], monoDir);
  await assertCleanAudit("moon-polyglot", monoDir);

  succeeded = true;
  console.log("\nMold v2.0 smoke test PASSED end-to-end across all 3 matrices!");
} finally {
  if (!keepTemp && succeeded) {
    for (const dir of tempDirs) {
      await rm(dir, { recursive: true, force: true });
    }
  } else if (tempDirs.length > 0) {
    console.log(`\nKept smoke-test temp directories:\n${tempDirs.map((d) => `  - ${d}`).join("\n")}`);
  }
}
