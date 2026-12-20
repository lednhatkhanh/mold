# Mold

Antigravity-first project blueprint, strict toolchain configurator, and skill orchestrator for **Next.js (TypeScript-only)** applications.

See [SPEC.md](./SPEC.md) for the complete approved specification and decision log.

## Included Skills

| Skill | Purpose |
|---|---|
| `mold-init` | Scaffold a new Next.js project (asks single-app `src/` vs. Turborepo monorepo), checks global skills to avoid duplicates, configures toolchain & `.agents/hooks.json`, installs project-only library skills, and verifies with `pnpm verify:fast`. |
| `mold-add-drizzle` | Add Drizzle ORM + `drizzle-kit` with pnpm 12 native skill approval (CLI + skill, no MCP) and strict import boundaries. |
| `mold-add-auth` | Add Better Auth (`src/server/auth.ts`, `better-auth/skills`, `safe-action-better-auth`) wired into Zod-validated env and `authedAction`. |
| `mold-audit` | Audit an existing repository against Mold v1 rules and global-vs-project skill hygiene without silently modifying files. |
| `mold-refresh` | On-demand workflow that runs `scripts/check-upstream.ts`, inspects changed docs/releases, re-evaluates ecosystem best practices, and proposes updates for your review before editing Mold. |

## Scripts

- `pnpm typecheck` — Strict TypeScript check (`tsc --noEmit`) across Mold's `.ts` scripts and hook templates.
- `node scripts/check-global-skills.ts [--project <path>] [--json]` — Lists global skills, flags duplicates across global directories, and detects project skills overlapping global ones.
- `node scripts/check-upstream.ts [--write-baseline] [--json]` — Checks Node LTS, npm package dist-tags & pnpm 12 native `skills` metadata, official AI doc hashes/`lastUpdated`, and local global skills against `baseline.json`.

All scripts and hook templates use **native Node 26+ TypeScript** (`erasableSyntaxOnly: true` + `allowImportingTsExtensions: true`) with zero runtime dependencies. Project skill installs always use **`pnpm dlx skills`** (never `npx skills`).

## Linking into Antigravity (Later)

Mold is kept standalone in `/Users/klausle/workspace/mold` for now. When you are ready to enable it across all workspaces:

```bash
ln -s /Users/klausle/workspace/mold ~/.gemini/config/plugins/mold
```

Alternatively, register it via `~/.gemini/config/plugins.json`. Because Mold uses progressive-disclosure **Skills** with no global `rules/AGENTS.md`, it adds zero rule overhead to non-Next.js repositories.
