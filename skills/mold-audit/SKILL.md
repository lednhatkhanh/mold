---
name: mold-audit
description: >-
  Audits an existing Next.js/TypeScript repository against Mold v1 standards and
  checks global-vs-project skill hygiene without silently modifying files. Use when
  reviewing, checking, or bringing an existing repo up to Mold standards.
---

# mold-audit

Audit an existing repository against Mold v1.3 rules (see `SPEC.md` at the Mold plugin root) and produce a prioritized, read-only gap report before making any edits.

## Steps

1. **Run the automated Mold auditor (covers skill hygiene, toolchain, boundaries & escapes in <200ms):**
   ```bash
   node <mold-root>/scripts/audit-project.ts --project .
   ```
   This deterministically checks:
   - Global skill duplicates and project `.agents/skills/` overlaps.
   - `package.json` (`"type": "module"`, `packageManager`, `#/*` `imports`, banned dependencies, unpinned `0.x`/`rc` specs) and `pnpm-workspace.yaml` (`minimumReleaseAge`, `skills.dirs`, exact-pinned catalog entries).
   - `tsconfig.json` strict flags (no `baseUrl`), `next.config.ts` (`reactCompiler`, `cacheComponents`), `.oxlintrc.json`, `oxfmt.config.ts`, `AGENTS.md` size (<24 KB), `.agents/hooks.json`, and `playwright.config.ts` (never `next dev`).
   - Source boundaries under `src/**`: missing `import "server-only"`, cross-feature deep imports, `as unknown as` escapes, unjustified `useMemo`/`useCallback`/`React.memo`, and generic `index.ts` barrel files.

2. **Perform high-judgment architectural review** (what static regex/JSON checks cannot prove):
   - **DTO & authz boundaries:** Are raw DB rows ever passed from RSC to `"use client"`? Does every mutation enforce authentication & resource ownership inside `authedAction` / server queries rather than `proxy.ts` alone?
   - **React & Next.js discipline:** `useEffect` misuse (derived state, data fetching, hydration band-aids), missing `<Suspense>` around async RSC / `nuqs` / `foxact` `noSSR()`, or broad `revalidatePath("/")` wipes instead of typed cache tags.
   - **Error & state design:** Expected failures modeled with `Result<T, E>` + exhaustive `switch`, discriminated unions instead of multi-boolean state flags, and state placed in the right tier of Mold's state hierarchy.

3. **Report findings** grouped into:
   - **Critical** (security, boundary violations, broken harness, banned dependencies)
   - **Recommended** (toolchain flags, compiler/formatter gaps, missing skills)
   - **Hygiene** (duplicate skills, dead code, minor naming drift)

4. **Wait for approval** before applying fixes.
