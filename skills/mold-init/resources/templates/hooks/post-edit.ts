import { execFileSync } from "node:child_process";
import { extname } from "node:path";

type PostToolUsePayload = {
  readonly cwd?: string;
  readonly toolCall?: {
    readonly args?: {
      readonly Path?: string;
    };
  };
};

const SUPPORTED_EXTS = new Set([".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".css", ".json"]);

async function readStdin(): Promise<string> {
  let raw = "";
  for await (const chunk of process.stdin) {
    raw += String(chunk);
  }
  return raw;
}

try {
  const raw = await readStdin();
  const payload = (raw ? JSON.parse(raw) : {}) as PostToolUsePayload;
  const filePath = payload.toolCall?.args?.Path;
  const cwd = payload.cwd;

  if (typeof filePath === "string" && typeof cwd === "string" && SUPPORTED_EXTS.has(extname(filePath))) {
    execFileSync("pnpm", ["exec", "oxlint", "--fix", "--no-error-on-unmatched-pattern", filePath], {
      cwd,
      stdio: "ignore",
      timeout: 10_000,
    });
    execFileSync("pnpm", ["exec", "oxfmt", "--no-error-on-unmatched-pattern", filePath], {
      cwd,
      stdio: "ignore",
      timeout: 10_000,
    });
  }
} catch {
  // PostToolUse hooks fail open; never block editing on a transient hook error.
}

process.stdout.write("{}");
