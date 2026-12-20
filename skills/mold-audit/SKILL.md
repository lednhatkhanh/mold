---
name: mold-audit
description: >-
  Audits an existing Next.js/TypeScript repository against Mold v1 standards and
  checks global-vs-project skill hygiene without silently modifying files. Use when
  reviewing, checking, or bringing an existing repo up to Mold standards.
---

# mold-audit

Audit an existing repository against Mold v1 rules (see `SPEC.md` at the Mold plugin root) and produce a prioritized, read-only gap report before making any edits.

## Steps

1. **Run global/project skill audit:**
   ```bash
   node <mold-root>/scripts/check-global-skills.ts --project .
   ```
   Flag any project skill in `.agents/skills/` that duplicates an already-global skill, and flag duplicate global skills.

2. **Check every Mold v1 area:**
   - **Toolchain & runtime:** ESM-only (`"type": "module"`), active Node LTS in `.nvmrc`/`engines.node`, `pnpm` 12 (`packageManager`, `catalog`, `minimumReleaseAge`, `allowBuilds`, `skills.dirs`), exact-pinned `0.x`/`beta`/`rc` packages, `oxlint-tsgolint` alignment.
   - **TypeScript:** `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `verbatimModuleSyntax`, `erasableSyntaxOnly`, `allowImportingTsExtensions` (or `rewriteRelativeImportExtensions`), explicit `.ts`/`.tsx` imports, `#/*` imports (no `baseUrl`).
   - **Oxc & lint rules:** `oxlint --type-aware --deny-warnings --format=agent`, `nextjs` and `node` plugins, `node/no-process-env` (off in `src/env/**`, root configs, scripts, e2e), `typescript/explicit-module-boundary-types` on public boundaries, `@shadcn/lint` via `jsPlugins`, `unicorn/filename-case` (`kebabCase`), `typescript/consistent-type-definitions: ["error", "type"]` (except `**/*.d.ts`), `oxfmt` (`sortImports` + `sortTailwindcss` with `functions: ["cn"]`), `no-restricted-imports` for installed boundaries (`next/router`, `next/head`, `foxact/*`, pure `src/domain/**`), and check `package.json` for disallowed dependencies (`lodash*`, `moment`/`date-fns`/`dayjs`, `clsx`/`tailwind-merge`/`classnames`, `@radix-ui/*`/`@base-ui/*`/`@headlessui/*`, `react-hook-form`/`formik`, `@t3-oss/env-nextjs`, etc.).
   - **Layout & boundaries:** Mandatory `src/`, kebab-case filenames, no generic barrel files, pure `src/domain/**`, `import "server-only"` on `src/server/**` and `src/features/*/server/**`, no raw `process.env` outside `src/env/**`, no `console.*` in `src/**`, no cross-feature deep imports.
   - **React / Next.js:** `reactCompiler: true` + `experimental.turbopackRustReactCompiler: true`, `logging.browserToTerminal: true`, no manual `useMemo`/`useCallback`/`React.memo` without reason, strict `useEffect` discipline, explicit `<Suspense>` boundaries, typed cache tags over `revalidatePath("/")`.
   - **Security & errors:** Action-level authz, DTO projection, XSS bans, `Result<T, E>` + exhaustive `switch`.
   - **Agent harness & verification:** Slim `AGENTS.md` (no `CLAUDE.md` shim required in v1), `.agents/hooks.json`, `knip` in `pnpm verify`, E2E against `next build && next start` (never `next dev`).

3. **Report findings** grouped into:
   - **Critical** (security, boundary violations, broken harness, banned dependencies)
   - **Recommended** (toolchain flags, compiler/formatter gaps, missing skills)
   - **Hygiene** (duplicate skills, dead code, minor naming drift)

4. **Wait for approval** before applying fixes.
