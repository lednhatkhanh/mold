# Agent Harness Reference (Antigravity-First)

## Project Files

- `AGENTS.md`: Concise project rules, architecture summary, state hierarchy, banned imports, commands, and Ask vs. Decide boundary. Keep well under Antigravity's 24 KB per-file rule cap.
- **No `CLAUDE.md` shim** in v1 (deferred).
- `.agents/hooks.json`: Antigravity lifecycle hooks using camelCase protojson payloads:
  - `PostToolUse` (`edit_file|write_file`) → `node ./hooks/post-edit.ts` (<5ms: records edited file paths into a per-conversation dirty marker under `artifactDirectoryPath/scratch/` without mutating files mid-turn, preventing stale `edit_file` targets).
  - `Stop` → `node ./hooks/on-stop.ts` (guarded by `continuationActive`, `terminationReason === "NO_TOOL_CALL"`, and the dirty marker so pure Q&A/planning turns stay instant; batches `oxlint --fix` + `oxfmt` on touched files and runs `pnpm -s verify:fast`).

## Global vs. Project Skills

Always reuse globally installed skills instead of duplicating them into `.agents/skills/`:
- Global Next.js: `next-dev-loop`, `next-bundle-optimizer`, `next-performance`, plus `next-devtools` MCP.
- Global browser testing: `playwright-cli` (`~/.agents/skills/playwright-cli`).
- Global TS/Node/DB/UI: `typescript-magician`, `node`, `postgres`, `vercel-composition-patterns`, `web-design-guidelines`, `react-best-practices`, `a11y-debugging`, `modern-web-guidance`, `context7` MCP.

## Runtime Debugging vs. E2E Testing

- **During dev iteration:** Use global `next-dev-loop` + `next-devtools` MCP + `agent-browser --enable react-devtools` (`react tree --json`, `react inspect <id> --json`, `react suspense --json`).
- **For E2E verification:** Use global `playwright-cli` + Playwright Test against `next build && next start` (never `next dev`) with `@axe-core/playwright`.

## Test Integrity Guard

Agents must **never** weaken `expect(...)` assertions, delete tests, or add `test.skip` / `test.only` / `test.fixme` to make tests pass without explicit user approval and a `TEST-INTENT: <reason>` justification.

## Two-Tier Verification Loop

- **Fast loop (`pnpm verify:fast`):** `format:check` + `typecheck` + `lint` + `test:changed` while iterating.
- **Completion gate (`pnpm verify`):** `format:check` + `typecheck` + `lint` + `knip` + `test` + `next build` + `e2e` before marking a task done.

## Ask vs. Decide Boundary

- **Decide autonomously:** Editing files within requested task scope, adding focused tests, running `verify:fast` / `verify`, refactoring local helpers inside a feature.
- **Ask first:** Adding new dependencies, opting into Drizzle/Better Auth/Jotai/TanStack Query, destructive DB migrations, breaking public route/API changes, changing `expect(...)` assertions, or modifying global Antigravity config.
