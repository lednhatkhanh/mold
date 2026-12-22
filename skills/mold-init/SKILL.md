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

Initialize a new Next.js (TypeScript-only) project following Mold v1.3 standards. Keep the repo root clean (mandatory `src/`), reuse globally installed skills without duplication, use the deterministic scaffolder (`scripts/scaffold.ts`), and verify with `pnpm verify:fast` before finishing.

## Steps

### 1. Confirm topology & opt-ins (ask first)

Before writing files, ask the user:
1. **Repository topology:** Single-app (`src/`) **or** Turborepo monorepo (`apps/web/src` + `packages/*/src`)?
2. **Optional modules:** Does this project need **Drizzle ORM** (Postgres), **Better Auth**, or **TanStack Query v5**?
   - Do **not** install **Jotai** up front — defer until true cross-tree client-only UI state cannot live in RSC, `nuqs`, TanStack Query, or `foxact`.

### 2. Run the deterministic scaffolder

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run `scripts/scaffold.ts` with the chosen flags:

```bash
node <mold-root>/scripts/scaffold.ts \
  --target . \
  --topology single \
  [--drizzle] [--auth] [--query] [--minimal] \
  --install --skills
```

What `scaffold.ts` does deterministically:
- Detects active Node.js LTS + local pnpm 12 version and writes `.nvmrc`, `package.json` (`"type": "module"`, `"imports": { "#/*": "./src/*" }`, `catalog:` refs), and `pnpm-workspace.yaml` (`minimumReleaseAge`, `allowBuilds`, `skills.dirs`, exact-pinned `0.x`/`beta`/`rc` `catalog`).
- Scaffolds all Mold v1.3 configs (`AGENTS.md`, `.agents/hooks.json` + `post-edit.ts`/`on-stop.ts`, `.oxlintrc.json` with `@shadcn/lint` + `src/components/ui/**` override, `oxfmt.config.ts`, `tsconfig.json`, `next.config.ts` with `cacheComponents: true` + `partialPrefetching: true` + `reactCompiler: true`, `postcss.config.mjs`, `vitest.config.ts`, `playwright.config.ts`, `knip.json`, `lefthook.yml`, `.gitignore`, `turbo.json` in monorepo mode).
- Scaffolds app & lib starters (`src/app/{globals.css,layout.tsx,page.tsx}`, `src/env/{env.d.ts,server.ts,client.ts}`, `src/lib/{cn,result,safe-action,form,hooks/index}.ts`, unit tests, `e2e/home.spec.ts`) plus 3 canonical React Aria + Tailwind v4 + TanStack Form primitives (`src/components/ui/{button,text-field}.tsx`, `src/components/ui/form/form-text-field.tsx`) unless `--minimal` is passed.
- Checks global skills via `check-global-skills.ts` and installs only non-overlapping project skills via `pnpm dlx skills add ... -p -y` (excluding `safe-action-forms` and omitting any skill already present globally).

Read focused references only if customizing beyond defaults:
- [references/toolchain.md](./references/toolchain.md)
- [references/architecture.md](./references/architecture.md)
- [references/ui-and-state.md](./references/ui-and-state.md)
- [references/data-and-forms.md](./references/data-and-forms.md)
- [references/agent-harness.md](./references/agent-harness.md)

### 3. Wire requested opt-in modules

- **If Drizzle requested:** follow `mold-add-drizzle` (pnpm 12 native skill + CLI, **no MCP**).
- **If Better Auth requested:** follow `mold-add-auth` (`better-auth/skills` + `llms.txt`, **no MCP** — replaces the fail-closed `authedAction` stub).
- **If TanStack packages ship intent skills:** run `pnpm dlx @tanstack/intent@latest install`.

### 4. Verify before handoff

1. Run `pnpm format && pnpm verify:fast`.
2. Run `node <mold-root>/scripts/audit-project.ts --project .` and confirm **zero** Critical/Recommended findings and **zero** global/project skill overlaps.
3. Report: chosen topology, installed packages (and exact-pinned unstable ones), installed project skills vs. reused global skills, and verification output.
