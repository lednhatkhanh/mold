---
name: mold-init
description: >-
  Scaffolds and configures a new Next.js (App Router, TypeScript-only) project using
  Mold standards: latest Node.js LTS, pnpm 12, strict modern TypeScript with .ts/.tsx
  extension imports and erasableSyntaxOnly, oxlint/oxfmt/@shadcn-lint, Tailwind v4, cn,
  React Aria, foxact, nuqs, next-safe-action, TanStack Form, Zod 4, native Temporal,
  es-toolkit, Antigravity hooks, and global-aware library skill installation. Use when
  the user asks to initialize, bootstrap, or set up a new project with Mold.
---

# mold-init

Initialize a new Next.js (TypeScript-only) project following Mold v1 standards. Keep the repo root clean (mandatory `src/`), reuse globally installed skills without duplication, and verify with `pnpm verify:fast` before finishing.

## Steps

### 1. Confirm topology & opt-ins (ask first)

Before writing files, ask the user:
1. **Repository topology:** Single-app (`src/`) **or** Turborepo monorepo (`apps/web/src` + `packages/*/src`)?
2. **Optional modules:** Does this project need **Drizzle ORM** (Postgres), **Better Auth**, or **TanStack Query v5**?
   - Do **not** install **Jotai** up front — defer until true cross-tree client-only UI state cannot live in RSC, `nuqs`, TanStack Query, or `foxact`.

### 2. Check global skills (zero duplication)

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run:

```bash
node <mold-root>/scripts/check-global-skills.ts
```

Record every skill already installed globally (typically `next-dev-loop`, `next-bundle-optimizer`, `next-performance`, `playwright-cli`, `typescript-magician`, `node`, `postgres`, `vercel-composition-patterns`, `web-design-guidelines`, etc.). **Never** install those into `.agents/skills/`.

### 3. Resolve latest compatible versions

Never hardcode stale versions from memory:
- Check the active Node.js LTS (`node -v`, and latest LTS if needed) and set `.nvmrc` + `engines.node`.
- Check pnpm (`pnpm -v`) and set `packageManager` in `package.json`.
- Always set `"type": "module"` (ESM-only) and `"imports": { "#/*": "./src/*" }` (no `baseUrl`).
- Install latest compatible versions via pnpm; **exact-pin** unstable `0.x`, `beta`, and `rc` packages (`oxfmt`, `@shadcn/lint`, `cn`, `foxact`, and if enabled `drizzle-orm`, `drizzle-kit`, `better-auth`) inside `pnpm-workspace.yaml` `catalog`.
- Keep `oxlint-tsgolint` aligned with the installed `typescript` minor.

See [references/toolchain.md](./references/toolchain.md) for exact rules.

### 4. Scaffold layout, configs, and starters

Copy and adapt templates from [resources/templates/](./resources/templates/):
- `AGENTS.md.tmpl` → `AGENTS.md` (**no `CLAUDE.md` shim** in v1)
- `hooks.json.tmpl` → `.agents/hooks.json`
- `hooks/post-edit.ts` → `.agents/hooks/post-edit.ts`
- `hooks/on-stop.ts` → `.agents/hooks/on-stop.ts`
- `tsconfig.json.tmpl` → `tsconfig.json` (in monorepo: base + `apps/web/tsconfig.json`)
- `oxlintrc.json.tmpl` → `.oxlintrc.json`
- `oxfmt.config.ts.tmpl` → `oxfmt.config.ts`
- `next.config.ts.tmpl` → `next.config.ts`
- `pnpm-workspace.yaml.tmpl` → `pnpm-workspace.yaml`
- `turbo.json.tmpl` → `turbo.json` (monorepo mode only, includes `"agentGuidance": true`)
- `src-starters/` → `src/env/server.ts`, `src/env/client.ts`, `src/lib/result.ts`, `src/lib/cn.ts`, `src/lib/hooks/index.ts`, `src/lib/safe-action.ts`, `src/lib/form.ts`

Read these focused references as needed:
- [references/toolchain.md](./references/toolchain.md)
- [references/architecture.md](./references/architecture.md)
- [references/ui-and-state.md](./references/ui-and-state.md)
- [references/data-and-forms.md](./references/data-and-forms.md)
- [references/agent-harness.md](./references/agent-harness.md)

Ensure scripts in `package.json` include:
- `typecheck`: `tsc --noEmit`
- `lint`: `oxlint --type-aware --deny-warnings --format=agent`
- `format`: `oxfmt`
- `format:check`: `oxfmt --check`
- `test`: `vitest run`
- `test:changed`: `vitest run --changed`
- `e2e`: `playwright test`
- `verify:fast`: `pnpm format:check && pnpm typecheck && pnpm lint && pnpm test:changed`
- `verify`: `pnpm format:check && pnpm typecheck && pnpm lint && knip && pnpm test && next build && pnpm e2e`

### 5. Install project-only library skills

Always use **`pnpm dlx skills`** (never `npx skills`). Only install skills that are **not** already global:

- **Always:**
  - `pnpm dlx skills add https://react-aria.adobe.com -p -y`
  - `pnpm dlx skills add toss/es-toolkit -p -y`
  - `pnpm dlx skills add next-safe-action/skills -p --exclude safe-action-forms -y` — excludes `safe-action-forms` (targets banned React Hook Form). Only include `safe-action-better-auth` when Better Auth is installed, and `safe-action-tanstack-query` when TanStack Query is installed.
- **If monorepo:**
  - `pnpm dlx skills add vercel/turborepo -p -y`
- **If TanStack packages ship intent skills:**
  - `pnpm dlx @tanstack/intent@latest install`
- **If Drizzle requested:** follow `mold-add-drizzle` (pnpm 12 native skill + CLI, **no MCP**).
- **If Better Auth requested:** follow `mold-add-auth` (`better-auth/skills` + `llms.txt`, **no MCP**).
- **Do NOT install globally-present skills:** skip `playwright-cli`, `next-dev-loop`, `next-bundle-optimizer`, `next-performance`, etc.

### 6. Verify before handoff

1. Run `pnpm verify:fast` (or `pnpm format:check && pnpm typecheck && pnpm lint` if no tests exist yet).
2. Run `node <mold-root>/scripts/check-global-skills.ts --project .` and confirm **zero** project skills overlap global skills.
3. Report: chosen topology, installed packages (and exact-pinned unstable ones), installed project skills vs. reused global skills, and verification output.
