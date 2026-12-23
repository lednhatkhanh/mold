import { mkdir, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, extname, join } from "node:path";

type PostToolUsePayload = {
  readonly conversationId?: string;
  readonly artifactDirectoryPath?: string;
  readonly error?: string;
  readonly toolCall?: {
    readonly args?: {
      readonly Path?: string;
    };
  };
};

type DirtyState = {
  readonly files: string[];
};

const SUPPORTED_EXTS = new Set([
  ".ts",
  ".tsx",
  ".js",
  ".jsx",
  ".mjs",
  ".cjs",
  ".mts",
  ".cts",
  ".css",
  ".json",
  ".rs",
  ".toml",
  ".tf",
  ".tfvars",
  ".hcl",
  ".yml",
  ".yaml",
]);

async function readStdin(): Promise<string> {
  let raw = "";
  for await (const chunk of process.stdin) {
    raw += String(chunk);
  }
  return raw;
}

function getDirtyFilePath(payload: PostToolUsePayload): string {
  const safeId = (payload.conversationId ?? "default").replace(/[^a-zA-Z0-9_-]/g, "_");
  if (typeof payload.artifactDirectoryPath === "string" && payload.artifactDirectoryPath.length > 0) {
    return join(payload.artifactDirectoryPath, "scratch", `.mold-dirty-${safeId}.json`);
  }
  return join(tmpdir(), `.mold-dirty-${safeId}.json`);
}

try {
  const raw = await readStdin();
  const payload = (raw ? JSON.parse(raw) : {}) as PostToolUsePayload;

  // Never mark dirty if the tool call itself failed.
  if (typeof payload.error === "string" && payload.error.length > 0) {
    process.stdout.write("{}");
    process.exit(0);
  }

  const filePath = payload.toolCall?.args?.Path;
  if (typeof filePath === "string" && SUPPORTED_EXTS.has(extname(filePath))) {
    const markerPath = getDirtyFilePath(payload);
    await mkdir(dirname(markerPath), { recursive: true });

    let existing: string[] = [];
    try {
      const prev = JSON.parse(await readFile(markerPath, "utf8")) as DirtyState;
      if (Array.isArray(prev.files)) existing = prev.files;
    } catch {
      // No marker yet for this turn.
    }

    if (!existing.includes(filePath)) {
      existing.push(filePath);
    }

    const nextState: DirtyState = { files: existing };
    await writeFile(markerPath, `${JSON.stringify(nextState)}\n`, "utf8");
  }
} catch {
  // PostToolUse hooks fail open; never block editing on a transient hook error.
}

process.stdout.write("{}");
