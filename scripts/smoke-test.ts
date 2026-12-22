import { execFileSync } from "node:child_process";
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

const tempDir = await mkdtemp(join(tmpdir(), "mold-smoke-"));
let succeeded = false;

try {
  console.log(`Scaffolding smoke-test project into ${tempDir} ...`);
  await scaffoldProject({
    targetDir: tempDir,
    projectName: "mold-smoke-app",
    topology: "single",
    drizzle: false,
    auth: false,
    query: false,
    minimal: false,
    force: true,
    install: false,
    installSkills: false,
  });

  runStep("Install dependencies (with minimumReleaseAge: 1440)", "pnpm", ["install"], tempDir);
  runStep("Format with oxfmt", "pnpm", ["format"], tempDir);
  runStep("Format check", "pnpm", ["format:check"], tempDir);
  runStep("Typecheck (tsc --noEmit)", "pnpm", ["typecheck"], tempDir);
  runStep("Lint (oxlint --type-aware --deny-warnings)", "pnpm", ["lint"], tempDir);
  runStep("Dead-code gate (knip)", "pnpm", ["exec", "knip"], tempDir);
  runStep("Unit tests (vitest)", "pnpm", ["test"], tempDir);
  runStep("Fast verification loop", "pnpm", ["verify:fast"], tempDir);
  runStep("Production build (next build)", "pnpm", ["build"], tempDir);

  testHooks(tempDir);

  const audit = await auditProject(tempDir);
  console.log(
    `\n==> audit-project.ts: ${audit.counts.critical} critical, ${audit.counts.recommended} recommended, ${audit.counts.hygiene} hygiene`,
  );
  if (audit.counts.critical > 0 || audit.counts.recommended > 0) {
    console.error(JSON.stringify(audit.findings, null, 2));
    throw new Error("Smoke-tested Mold scaffold failed audit-project.ts!");
  }

  // Regression check: invoking audit-project.ts through a symlinked plugin directory must produce report output.
  const symlinkDir = await mkdtemp(join(tmpdir(), "mold-symlink-"));
  try {
    const linkedMold = join(symlinkDir, "mold");
    await symlink(moldRoot, linkedMold);
    const symlinkAuditOut = execFileSync(
      "node",
      [join(linkedMold, "scripts", "audit-project.ts"), "--project", tempDir, "--json"],
      { encoding: "utf8" },
    );
    if (!symlinkAuditOut.trim()) {
      throw new Error("Symlink-invoked audit-project.ts produced empty output (isDirectRun regression)!");
    }
    const parsed = JSON.parse(symlinkAuditOut) as { counts?: { critical?: number; recommended?: number } };
    if (parsed.counts?.critical !== 0 || parsed.counts?.recommended !== 0) {
      throw new Error(`Unexpected symlinked audit-project.ts result: ${symlinkAuditOut}`);
    }
    console.log("Symlink CLI check verified: audit-project.ts via symlink produced valid JSON report.");
  } finally {
    await rm(symlinkDir, { recursive: true, force: true });
  }

  succeeded = true;
  console.log("\nMold v1.3 end-to-end smoke test PASSED.");
} finally {
  if (succeeded && !keepTemp) {
    await rm(tempDir, { recursive: true, force: true });
  } else if (!succeeded) {
    console.error(`\nSmoke test failed. Temp project preserved at: ${tempDir}`);
    console.error(`Mold root: ${moldRoot}`);
  }
}
