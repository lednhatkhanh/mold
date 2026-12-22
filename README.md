# Mold

**Stop re-explaining your Next.js stack to AI coding agents.**

Mold is an Antigravity-first plugin that scaffolds modern **Next.js (App Router, TypeScript-only)** projects with strict, tool-enforced configs, installs only the library AI skills you don't already have globally, and tracks upstream releases and docs so your blueprint never goes stale.

- **Zero rule pollution:** Progressive-disclosure **Skills** only — no global `rules/AGENTS.md` — so your Go, Rust, Terraform, or legacy repos stay completely untouched.
- **Global-skill aware:** Scans your global and plugin skills before running `pnpm dlx skills add ... -p -y`, preventing duplicate skills across your machine and projects.
- **Tool-enforced correctness:** Strict TypeScript (`.ts`/`.tsx` imports, `erasableSyntaxOnly`, `type` over `interface`), `oxlint --type-aware --deny-warnings --format=agent`, `oxfmt` (`sortImports` + `sortTailwindcss` with `functions: ["cn"]`), full `@shadcn/lint` policy (with `src/components/ui/**` override), and Antigravity-native `.agents/hooks.json` (zero mid-turn file mutation; skips `verify:fast` on pure Q&A turns).
- **Deterministic CLI + smoke-tested templates:** Zero-dependency Node 26+ TypeScript CLIs (`scaffold.ts`, `audit-project.ts`, `check-upstream.ts`, `smoke-test.ts`) verify every template end-to-end against `oxfmt`, `tsc`, `oxlint --type-aware`, `knip`, `vitest`, and `next build`.

---

## The Opinionated Stack (v1 — Next.js + TypeScript)

| Layer | Choice | Highlights |
|---|---|---|
| **Runtime & PM** | Latest Node.js LTS, ESM-only, **pnpm 12+** | Resolved at scaffold time (`.nvmrc`, `engines.node`, `packageManager`); pnpm `catalog`, `minimumReleaseAge`, explicit `allowBuilds`, and native `skills` approvals |
| **Language & Style** | Latest compatible **TypeScript** + `oxlint-tsgolint` | `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `verbatimModuleSyntax`, `erasableSyntaxOnly`, explicit `.ts`/`.tsx` imports, `#/*` via `package.json` `imports` (no `baseUrl`), **kebab-case** filenames, **`type` over `interface`** (except declaration merging / extensible contracts), **functions over classes** (without banning `class`) |
| **Lint & Format** | **Oxlint** + **`@shadcn/lint`** + **Oxfmt** | `--type-aware --deny-warnings --format=agent`, `nextjs` & `node` plugins, `vitest` on tests, `unicorn/filename-case`, `jsx-a11y`, `import/no-cycle`, `node/no-process-env`, `no-restricted-imports` (installed packages + `src/domain/**` purity), native `sortImports`, and `sortTailwindcss` with `functions: ["cn"]` |
| **Framework & UI** | **Next.js** (App Router) + React 19 + **Tailwind CSS v4** | `cacheComponents: true` + `partialPrefetching: true`, `reactCompiler: true` + `experimental.turbopackRustReactCompiler: true`, `logging.browserToTerminal: true`, **`cn`** (replaces `clsx`/`tailwind-merge`), **React Aria** (with 3 golden UI + form starters), **`foxact`** (via `src/lib/hooks/index.ts`) |
| **State, Data & Forms** | RSC + `'use cache'`, **`nuqs`**, **`next-safe-action`**, **TanStack Form**, **Zod 4** | Ordered state hierarchy, direct Zod 4 env validation (`src/env/{server,client}.ts`, no `@t3-oss/env-nextjs`), React Aria `<Form>` + `useActionState` for trivial 1–3 field forms, native ES2026 **`Temporal`**, **`es-toolkit`** (native modern JS/TS first) |
| **Opt-In Modules** | **Turborepo**, **Drizzle ORM + Kit**, **Better Auth**, **TanStack Query v5**, **Jotai** | Added only when needed. Drizzle uses pnpm 12 native skill + CLI (**no MCP**). Better Auth uses `better-auth/skills` + `llms.txt` (**no MCP** by default). Jotai requires a per-request `<Provider>` |
| **Testing & Hygiene** | **Vitest**, **Playwright CLI**, `@axe-core/playwright`, **`knip`**, **Lefthook** | Two-tier loop (`pnpm verify:fast` vs. `pnpm verify`); E2E always runs against `next build && next start` (never `next dev`); test integrity guard (`TEST-INTENT:`) |

---

## Quick Start (Install into Antigravity)

### Prerequisites
- **Node.js 26+** (active LTS with native `.ts` execution and built-in `Temporal`)
- **pnpm 12+**
- **Antigravity**

### Option A — Global live link (recommended)

Clone Mold once and symlink it into your Antigravity plugins directory:

```bash
git clone https://github.com/lednhatkhanh/mold.git ~/mold
ln -s ~/mold ~/.gemini/config/plugins/mold
```

- Antigravity discovers it automatically on the next turn (edits to `~/mold` apply live).
- If it doesn't appear immediately in **Customizations → Plugins**, refresh the UI or restart the desktop app.
- To unlink later:
  ```bash
  rm ~/.gemini/config/plugins/mold
  ```

### Option B — Try in a single workspace first

Clone Mold anywhere (for example `~/workspace/mold`), then create `.agents/plugins.json` inside one test project:

```json
{
  "entries": [
    {
      "path": "~/workspace",
      "include_only": ["mold"]
    }
  ]
}
```

---

## How to Use

Invoke Mold naturally in chat — Antigravity loads the matching skill on demand:

| Skill | Example Prompt | What It Does |
|---|---|---|
| **`mold-init`** | *"Initialize this project with mold"* | Asks single-app (`src/`) vs. Turborepo monorepo + opt-ins (Drizzle, Better Auth, TanStack Query), checks global skills to avoid duplicates, resolves latest compatible versions, scaffolds configs/hooks/starters, installs project-only library skills via `pnpm dlx skills`, and verifies with `pnpm verify:fast`. |
| **`mold-add-drizzle`** | *"Add Drizzle ORM with mold"* | Installs matching exact-pinned `drizzle-orm` + `drizzle-kit`, approves the pnpm 12 native `drizzle` skill (CLI + skill only, no MCP), scaffolds `drizzle.config.ts` and `src/server/db/`, adds `DATABASE_URL` to `src/env/server.ts`, and enforces lint boundaries. |
| **`mold-add-auth`** | *"Add Better Auth with mold"* | Installs exact-pinned `better-auth`, adds `better-auth/skills` (and `safe-action-better-auth` when applicable), validates auth env vars with Zod, scaffolds `src/server/auth.ts`, and wires `authedAction`. |
| **`mold-audit`** | *"Audit this repository against mold standards"* | Read-only audit checking Mold v1 rules, strict TS flags, banned imports, server/client boundaries, React Compiler, and global-vs-project skill duplicates. |
| **`mold-refresh`** | *"Run mold-refresh"* | On-demand drift check against upstream versions, docs, pnpm 12 native skills, global skill changes, and best practices. Outputs a **Refresh Review Proposal** and waits for your approval before editing Mold. |

---

## What `mold-init` Scaffolds

A minimal root with mandatory `src/` (or `apps/web/src/` + `packages/*/src/` in Turborepo mode):

```text
.
├─ AGENTS.md                     # Slim project rules, state hierarchy, stack restrictions, Ask vs. Decide
├─ .agents/
│  ├─ hooks.json                 # Antigravity PostToolUse (oxlint/oxfmt) & Stop (verify:fast)
│  ├─ hooks/{post-edit,on-stop}.ts
│  └─ skills/                    # Project-only skills (zero overlap with global skills)
├─ pnpm-workspace.yaml           # catalog, minimumReleaseAge, allowBuilds, skills.dirs
├─ .oxlintrc.json · oxfmt.config.ts · tsconfig.json · next.config.ts
├─ turbo.json                    # Monorepo mode only (with "agentGuidance": true)
└─ src/
   ├─ app/                       # Thin routes composing features
   ├─ features/<feature>/        # components/, server/, schema.ts, actions.ts, queries.ts
   ├─ domain/                    # Pure TS (no react, next, drizzle-orm, or server imports)
   ├─ server/                    # Shared server wrappers (import "server-only")
   ├─ components/ui/             # In-house React Aria + Tailwind + cn components (+ form/)
   ├─ env/{server,client}.ts     # Direct Zod 4 validation (only place process.env is allowed)
   └─ lib/{hooks/index,result,cn,safe-action,form}.ts
```

---

## Keeping Mold Up to Date

All scripts in Mold use **native Node 26+ TypeScript** (`erasableSyntaxOnly: true` + `allowImportingTsExtensions: true`) with **zero runtime dependencies**:

```bash
pnpm typecheck          # Strict tsc --noEmit across Mold's .ts scripts and hook templates
pnpm check:skills       # List global skills (excluding mold self-scan), flag duplicates & project overlaps
pnpm check:upstream     # Diff Node LTS, 29 npm packages + pnpm native skills, 42 docs, 4 skill repos & local skills
pnpm refresh:baseline   # Re-seed portable baseline.json + gitignored .mold-local.json after approval
pnpm scaffold -- --target <dir> --topology single|monorepo  # Deterministic Mold v1.3 project scaffolder
pnpm audit -- --project <dir>                               # Fast (<200ms) Mold v1.3 rule & boundary auditor
pnpm test:smoke         # End-to-end smoke test: scaffold -> install -> format -> tsc -> lint -> knip -> vitest -> next build -> hooks -> audit
```

**Human-in-the-loop refresh flow:**
1. Ask *"Run mold-refresh"* (or run `pnpm check:upstream`).
2. Review the proposed changes across versions, AI/pnpm-native skills, docs/configs, best practices, and global skill drift.
3. Approve only what you want → Mold updates its spec/templates/skills and advances `baseline.json`.

---

## Specification & Roadmap

See [SPEC.md](./SPEC.md) for the complete approved v1.3 specification, locked-in decisions, global-vs-project skill matrix, and approved engineering rules.

**Planned for v2:**
- `mold-go` — Next.js + Go BFF blueprint and conventions
- Platform services bundle (structured logging, OpenTelemetry tracing, Sentry, feature flags, email, object storage, Redis rate limiting, nonce-based CSP)
- Optional cross-agent `CLAUDE.md` (`@AGENTS.md`) shim
