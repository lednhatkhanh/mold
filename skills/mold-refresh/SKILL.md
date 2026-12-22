---
name: mold-refresh
description: >-
  On-demand workflow to check upstream versions (Node LTS, pnpm, npm dist-tags,
  pnpm 12 native skills), official AI docs, global skill drift, and ecosystem best
  practices, then produce a Refresh Review Proposal for user approval before updating
  Mold. Use when the user asks to refresh, update, or check Mold against upstream.
---

# mold-refresh

On-demand maintenance workflow for Mold (no scheduled job). **Never** silently edit Mold files or advance `baseline.json` — always present a **Refresh Review Proposal** and wait for explicit user approval first.

## Steps

### 1. Run upstream drift check

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run:

```bash
node <mold-root>/scripts/check-upstream.ts
```

> **Supply-chain quarantine alignment (`minimumReleaseAge: 1440`):** `check-upstream.ts` checks npm publish timestamps and **never** proposes bumping `baseline.json` to releases younger than 24 hours (`1440` minutes). Any `< 24h` release is listed separately under **Quarantined Releases (pending 24h maturity)** while `baseline.json` keeps the newest mature (`>= 24h`) version so fresh `pnpm install` never fails supply-chain quarantine.

### 2. Inspect changed sources & re-evaluate best practices

For every section that changed — **plus a proactive ecosystem best-practice pass**:
- Read the changed official docs / `llms.txt` / `.md` guides and release notes.
- Check **unstable/experimental status**:
  - Has `oxfmt` moved out of beta / 0.x?
  - Has `drizzle-orm` / `drizzle-kit` moved from RC to GA?
  - Has `experimental.turbopackRustReactCompiler` stabilized or changed config name?
  - Do `cn`, `@shadcn/lint`, `foxact`, or `better-auth` have breaking changes?
- Check **pnpm 12 native skills**:
  - Did any package newly ship a native `skills/` directory that replaces `pnpm dlx skills add`?
- Check **Next.js / Turborepo / Oxc / TypeScript alignment**:
  - Are `typescript` and `oxlint-tsgolint` still minor-aligned?
  - Did Next.js or Turborepo update their `AGENTS.md` / `agent-browser` / `next-dev-loop` guidance?
- Check **Global skill drift**:
  - Did the user install a new global skill that Mold should stop reinstalling per-project?
  - Are there duplicate global skills?

### 3. Present a Refresh Review Proposal

Respond with a concise structured proposal grouped into:
1. **Version & LTS Changes** (Node LTS, pnpm, TS/`oxlint-tsgolint`, pinned unstable packages — plus any **Quarantined Releases** pending 24h maturity, listed separately and not bumped yet)
2. **AI Skills & pnpm-Native Skills Changes**
3. **Documentation & Config Template Updates**
4. **Best-Practice Re-evaluation** (concrete recommendations — what to adopt, keep, or drop)
5. **Global Skill Drift**
6. **Fetch Errors / Moved URLs** (if any)

### 4. Apply only approved changes

Wait for the user's decision. Only after approval:
1. Update `SPEC.md`, `sources.json`, templates, and affected skills.
2. Re-seed the baseline:
   ```bash
   node <mold-root>/scripts/check-upstream.ts --write-baseline
   ```
3. Run `pnpm typecheck && pnpm test:smoke` to prove the updated versions and templates scaffold, format, typecheck, lint, test, and `next build` cleanly end-to-end.
4. Re-run `node <mold-root>/scripts/check-upstream.ts` to confirm zero drift.
