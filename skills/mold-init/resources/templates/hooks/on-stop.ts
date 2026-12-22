import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

type StopPayload = {
  readonly conversationId?: string;
  readonly artifactDirectoryPath?: string;
  readonly cwd?: string;
  readonly workspacePaths?: readonly string[];
  readonly terminationReason?: string;
  readonly continuationActive?: boolean;
};

type DirtyState = {
  readonly files?: readonly string[];
};

type ExecErrorLike = {
  readonly stdout?: string | Uint8Array;
  readonly stderr?: string | Uint8Array;
};

async function readStdin(): Promise<string> {
  let raw = "";
  for await (const chunk of process.stdin) {
    raw += String(chunk);
  }
  return raw;
}

function getDirtyFilePath(payload: StopPayload): string {
  const safeId = (payload.conversationId ?? "default").replace(/[^a-zA-Z0-9_-]/g, "_");
  if (typeof payload.artifactDirectoryPath === "string" && payload.artifactDirectoryPath.length > 0) {
    return join(payload.artifactDirectoryPath, "scratch", `.mold-dirty-${safeId}.json`);
  }
  return join(tmpdir(), `.mold-dirty-${safeId}.json`);
}

function resolveWorkspaceRoot(payload: StopPayload): string {
  if (typeof payload.cwd === "string" && payload.cwd.length > 0) return payload.cwd;
  const firstWorkspace = payload.workspacePaths?.[0];
  if (typeof firstWorkspace === "string" && firstWorkspace.length > 0) return firstWorkspace;
  // hooks.json lives in `.agents/`, so the parent directory is the workspace root.
  return dirname(process.cwd());
}

try {
  const raw = await readStdin();
  const payload = (raw ? JSON.parse(raw) : {}) as StopPayload;

  if (payload.terminationReason !== "NO_TOOL_CALL" || payload.continuationActive === true) {
    process.stdout.write("{}");
    process.exit(0);
  }

  const markerPath = getDirtyFilePath(payload);
  let touchedFiles: string[] = [];
  try {
    const state = JSON.parse(await readFile(markerPath, "utf8")) as DirtyState;
    if (Array.isArray(state.files)) {
      touchedFiles = state.files.filter((file): file is string => typeof file === "string" && existsSync(file));
    }
    await rm(markerPath, { force: true });
  } catch {
    // No code edits recorded during this turn (e.g. Q&A or planning turn) — skip verify:fast.
    process.stdout.write("{}");
    process.exit(0);
  }

  if (touchedFiles.length === 0) {
    process.stdout.write("{}");
    process.exit(0);
  }

  const cwd = resolveWorkspaceRoot(payload);
  const binDir = join(cwd, "node_modules", ".bin");
  if (!existsSync(binDir)) {
    // Dependencies have not been installed yet (e.g. mid-scaffold).
    process.stdout.write("{}");
    process.exit(0);
  }

  // Batch safe autofix & formatting once at turn end so mid-turn edit_file calls never hit stale targets.
  const oxlintBin = join(binDir, "oxlint");
  if (existsSync(oxlintBin)) {
    try {
      execFileSync(
        oxlintBin,
        ["--fix", "--no-error-on-unmatched-pattern", ...touchedFiles],
        { cwd, stdio: "ignore", timeout: 15_000 },
      );
    } catch {
      // Lint errors will be reported by verify:fast below.
    }
  }

  const oxfmtBin = join(binDir, "oxfmt");
  if (existsSync(oxfmtBin)) {
    try {
      execFileSync(oxfmtBin, ["--no-error-on-unmatched-pattern", ...touchedFiles], {
        cwd,
        stdio: "ignore",
        timeout: 15_000,
      });
    } catch {
      // Format issues will be reported by verify:fast below.
    }
  }

  try {
    execFileSync("pnpm", ["-s", "verify:fast"], {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 50_000,
    });
    process.stdout.write("{}");
  } catch (err) {
    const execErr = err as ExecErrorLike;
    const stdout = execErr.stdout ? String(execErr.stdout) : "";
    const stderr = execErr.stderr ? String(execErr.stderr) : "";
    const out = `${stdout}\n${stderr}`.trim();
    const tail = out.split("\n").slice(-30).join("\n");
    process.stdout.write(
      JSON.stringify({
        decision: "continue",
        reason: `pnpm verify:fast failed (note: touched files were auto-formatted by oxfmt, so re-read before editing). Fix the issues below before finishing:\n\n${tail}`,
      }),
    );
  }
} catch {
  process.stdout.write("{}");
}
