import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, rm } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { dirname, extname, join } from "node:path";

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

const JS_EXTS = new Set([".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".css", ".json"]);
const RUST_EXTS = new Set([".rs", ".toml"]);
const TF_EXTS = new Set([".tf", ".tfvars", ".hcl"]);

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

function resolveMoonBin(cwd: string): string | null {
  const localBin = join(cwd, "node_modules", ".bin", "moon");
  if (existsSync(localBin)) return localBin;
  const protoBin = join(homedir(), ".proto", "bin", "moon");
  if (existsSync(protoBin)) return protoBin;
  const homeBin = join(homedir(), ".moon", "bin", "moon");
  if (existsSync(homeBin)) return homeBin;
  try {
    execFileSync("moon", ["--version"], { stdio: "ignore", timeout: 3_000 });
    return "moon";
  } catch {
    return null;
  }
}

function runGate(cmd: string, args: readonly string[], cwd: string, timeoutMs = 55_000): string | null {
  try {
    execFileSync(cmd, [...args], {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: timeoutMs,
    });
    return null;
  } catch (err) {
    const execErr = err as ExecErrorLike;
    const stdout = execErr.stdout ? String(execErr.stdout) : "";
    const stderr = execErr.stderr ? String(execErr.stderr) : "";
    const out = `${stdout}\n${stderr}`.trim();
    return out.split("\n").slice(-30).join("\n");
  }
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
  const jsFiles = touchedFiles.filter((f) => JS_EXTS.has(extname(f)));
  const rustFiles = touchedFiles.filter((f) => RUST_EXTS.has(extname(f)));
  const tfFiles = touchedFiles.filter((f) => TF_EXTS.has(extname(f)));

  // 1. Batch safe autofix & formatting once at turn end (never mutating mid-turn).
  const binDir = join(cwd, "node_modules", ".bin");
  if (jsFiles.length > 0 && existsSync(binDir)) {
    const oxlintBin = join(binDir, "oxlint");
    if (existsSync(oxlintBin)) {
      try {
        execFileSync(oxlintBin, ["--fix", "--no-error-on-unmatched-pattern", ...jsFiles], {
          cwd,
          stdio: "ignore",
          timeout: 15_000,
        });
      } catch {
        // Lint errors will be reported by verify:fast below.
      }
    }
    const oxfmtBin = join(binDir, "oxfmt");
    if (existsSync(oxfmtBin)) {
      try {
        execFileSync(oxfmtBin, ["--no-error-on-unmatched-pattern", ...jsFiles], {
          cwd,
          stdio: "ignore",
          timeout: 15_000,
        });
      } catch {
        // Format errors will be reported by verify:fast below.
      }
    }
  }

  if (rustFiles.length > 0 && existsSync(join(cwd, "Cargo.toml"))) {
    try {
      execFileSync("cargo", ["fmt", "--all"], { cwd, stdio: "ignore", timeout: 15_000 });
    } catch {
      // Format errors will be reported below.
    }
  }

  if (tfFiles.length > 0 && existsSync(join(cwd, "infra", "gcp"))) {
    try {
      execFileSync("terraform", ["fmt", "-recursive"], {
        cwd: join(cwd, "infra", "gcp"),
        stdio: "ignore",
        timeout: 10_000,
      });
    } catch {
      // Format errors will be reported below.
    }
  }

  // 2. Run the stack-appropriate fast verification gate.
  let failure: string | null = null;
  let gateLabel = "verify:fast";

  const moonBin = existsSync(join(cwd, ".moon", "workspace.yml")) ? resolveMoonBin(cwd) : null;
  if (moonBin) {
    gateLabel = "moon run :verify-fast --affected";
    failure = runGate(moonBin, ["run", ":verify-fast", "--affected"], cwd);
  } else if (existsSync(join(cwd, "package.json")) && existsSync(binDir)) {
    gateLabel = "pnpm verify:fast";
    failure = runGate("pnpm", ["-s", "verify:fast"], cwd);
  } else if (existsSync(join(cwd, "Cargo.toml")) && rustFiles.length > 0) {
    gateLabel = "cargo clippy & unit tests";
    failure =
      runGate("cargo", ["fmt", "--all", "--", "--check"], cwd) ??
      runGate("cargo", ["clippy", "--all-targets", "--all-features", "--", "-D", "warnings"], cwd) ??
      runGate("cargo", ["test", "--lib", "--bins"], cwd);
  } else if (existsSync(join(cwd, "infra", "gcp", "terraform.tf")) && tfFiles.length > 0) {
    gateLabel = "terraform fmt/validate/test";
    const tfDir = join(cwd, "infra", "gcp");
    failure =
      runGate("terraform", ["fmt", "-check", "-recursive"], tfDir) ??
      runGate("terraform", ["validate"], tfDir) ??
      runGate("terraform", ["test"], tfDir);
  }

  if (failure !== null) {
    process.stdout.write(
      JSON.stringify({
        decision: "continue",
        reason: `${gateLabel} failed (note: touched files may have been auto-formatted, so re-read before editing). Fix the issues below before finishing:\n\n${failure}`,
      }),
    );
  } else {
    process.stdout.write("{}");
  }
} catch {
  process.stdout.write("{}");
}
