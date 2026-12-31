---
name: mold-add-drizzle
description: >-
  Adds Drizzle ORM and drizzle-kit to a Mold Next.js/TypeScript project using pnpm 12
  native skill approval (CLI + skill only, no MCP), exact-pinned RC/stable versions,
  strict import boundaries, and Testcontainers Postgres integration test guidance. Use
  when adding Drizzle ORM or a Postgres database to a Next.js/TypeScript project (even if Mold is not mentioned).
---

# mold-add-drizzle

Add Drizzle ORM + `drizzle-kit` cleanly to a Mold Next.js project.

## Rules

- **CLI + Skill only — skip Drizzle MCP.** The `drizzle` skill already covers CLI workflows (`generate`, `push`, `check`, `export`, `up`, `pull`).
- **Never duplicate the skill:** Use **either** pnpm 12 native approval (`pnpm approve drizzle-kit` / `permissions.drizzle-kit.skills: true`) **or** `pnpm exec drizzle-kit skills` — **never both**.
- **Exact-pin matching versions** of `drizzle-orm` and `drizzle-kit` in `pnpm-workspace.yaml` `catalog`.
- **Reuse global `postgres` skill** for Postgres performance/query tuning (do not install another Postgres skill).

## Steps

1. Run `<mold-root>/bin/mold add drizzle --target . --install` (pins matching `drizzle-orm` & `drizzle-kit` in `pnpm-workspace.yaml` `catalog:`, adds `db:generate` / `db:migrate` scripts, installs deps, and runs `pnpm approve drizzle-kit`), plus install the Postgres driver (`postgres` or `pg`).
2. Ensure global pnpm `~/.config/pnpm/config.yaml` includes `skills.dirs: [".agents/skills"]` so pnpm links the version-matched `drizzle` skill into `.agents/skills/`.
3. Add `DATABASE_URL` validation to `src/env/server.ts` (Zod 4 directly — no `@t3-oss/env-nextjs`).
4. Create:
   - `drizzle.config.ts` pointing at `src/server/db/schema.ts` and committed SQL migrations folder `drizzle/`.
   - `src/server/db/index.ts` starting with `import "server-only"`.
   - `src/server/db/schema.ts`.
5. Enforce the import boundary in `.oxlintrc.json` (remember oxlint `no-restricted-imports` overrides **replace** rather than merge with the root rule):
   - Add `drizzle-orm` and `drizzle-orm/*` to top-level `no-restricted-imports` and to `**/src/domain/**/*.ts` (preserving `next/router`, `next/head`, and `foxact` / `foxact/*`).
   - Add an override for `**/src/server/db/**/*.ts` and `**/src/features/*/server/**/*.ts` that keeps `next/router`, `next/head`, and `foxact` / `foxact/*` restrictions while permitting `drizzle-orm`.
6. Project query results to explicit serializable DTOs before passing them from RSC to client components, and use **Testcontainers (Postgres)** for integration tests against real migrations.
7. Verify with `pnpm verify:fast` and `<mold-root>/bin/mold check-skills --project .`.
