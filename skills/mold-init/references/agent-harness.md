# Agent Harness Reference (Antigravity-Only)

## Project Files

- `AGENTS.md`: Concise project rules, architecture summary, state hierarchy, restricted architectural imports, commands, progressive `mold add` escalation table, and Ask vs. Decide boundary. Keep well under Antigravity's **`24,000`-byte** per-file rule cap.
- **Antigravity-only:** Never generate `CLAUDE.md`, `.claude/`, `.cursor/`, `.cursorrules`, `.codex/`, `.windsurfrules`, or `.github/copilot-instructions.md`. Always pass `-a antigravity` to `skills add`.
- `.agents/hooks.json`: Native Antigravity lifecycle hooks using camelCase protojson payloads, backed by Mold's compiled Rust binary (`bin/mold hook`, <2ms startup, **zero Node.js dependency**):
  - `PostToolUse` (`edit_file|write_file`) → `mold hook post-edit` (records edited file paths into a per-conversation dirty marker under `artifactDirectoryPath/scratch/` without mutating files mid-turn).
  - `Stop` → `mold hook on-stop` (guarded by `continuationActive`, `terminationReason === "NO_TOOL_CALL"`, and the dirty marker so pure Q&A/planning turns stay instant; batches formatting on touched files and runs the stack-appropriate fast verification gate).

## Global vs. Project Skills

Always reuse globally installed Antigravity skills (`~/.gemini/config/skills/` and `~/.gemini/config/plugins/*/skills/`) instead of duplicating them into `.agents/skills/`:
- Global Next.js: `next-dev-loop`, `next-bundle-optimizer`, `next-performance`, plus `next-devtools` MCP.
- Global browser testing: `playwright-cli`.
- Global TS/Node/DB/UI: `typescript-magician`, `node`, `postgres`, `vercel-composition-patterns`, `web-design-guidelines`, `react-best-practices`, `a11y-debugging`, `modern-web-guidance`, `context7` MCP.
- Global Rust & Docker: `rust-best-practices`, `rust-review`, `docker-build-strategies`.
- Global Terraform & GCP: `terraform-style-guide`, `terraform-test`, `refactor-module`, `gcloud`.

## Runtime Debugging vs. E2E Testing

- **During dev iteration:** Use global `next-dev-loop` + `next-devtools` MCP + `agent-browser --enable react-devtools` (`react tree --json`, `react inspect <id> --json`, `react suspense --json`).
- **For E2E verification:** Use global `playwright-cli` + Playwright Test against `next build && next start` (never `next dev`) with `@axe-core/playwright`.

## Test Integrity Guard

Agents must **never** weaken `expect(...)` assertions, delete tests, or add `test.skip` / `test.only` / `test.fixme` to make tests pass without explicit user approval and a `TEST-INTENT: <reason>` justification.

## Vitest AI Testing Conventions

Follow [`https://vitest.dev/guide/learn/writing-tests-with-ai`](https://vitest.dev/guide/learn/writing-tests-with-ai) and [`https://vitest.dev/llms.txt`](https://vitest.dev/llms.txt):
- Always execute `vitest run` (never watch mode), and keep `restoreMocks: true` in `vitest.config.ts`.
- Use `vi.*` (never `jest.*`) and typed `vi.mock(import("./mod.ts"))` rather than string paths.
- Assert concrete behavior and real edge cases (empty inputs, boundaries, errors) instead of `toBeDefined()` or over-mocking internal call order; keep test names concise and scannable.

## Two-Tier Verification Loop

- **Fast loop (`pnpm verify:fast` / `moon run :verify-fast --affected` / `cargo clippy` + unit tests):** Run while iterating.
- **Completion gate (`pnpm verify` / full build + test + E2E):** Run before marking a task done.

## Ask vs. Decide Boundary

- **Decide autonomously:** Editing files within requested task scope, adding focused tests, running `verify:fast` / `verify`, refactoring local helpers inside a feature.
- **Ask first:** Adding new dependencies (`mold add ...`), destructive DB migrations, breaking public route/API changes, `terraform apply` / `teardown.sh`, changing `expect(...)` assertions, or modifying global Antigravity config.
