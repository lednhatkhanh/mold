import { execFileSync } from "node:child_process";

type StopPayload = {
  readonly cwd?: string;
  readonly terminationReason?: string;
  readonly continuationActive?: boolean;
};

type ExecErrorLike = {
  readonly stdout?: string | Buffer;
  readonly stderr?: string | Buffer;
};

async function readStdin(): Promise<string> {
  let raw = "";
  for await (const chunk of process.stdin) {
    raw += String(chunk);
  }
  return raw;
}

try {
  const raw = await readStdin();
  const payload = (raw ? JSON.parse(raw) : {}) as StopPayload;

  if (payload.terminationReason !== "NO_TOOL_CALL" || payload.continuationActive === true) {
    process.stdout.write("{}");
    process.exit(0);
  }

  const cwd = typeof payload.cwd === "string" ? payload.cwd : process.cwd();
  try {
    execFileSync("pnpm", ["-s", "verify:fast"], {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      timeout: 55_000,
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
        reason: `pnpm verify:fast failed. Fix the issues below before finishing:\n\n${tail}`,
      }),
    );
  }
} catch {
  process.stdout.write("{}");
}
