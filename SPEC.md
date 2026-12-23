# Mold — Specification & Decision Log

> **Status:** Approved v2.0 · 2026-12-23 (Moon monorepos replacing Turborepo completely, modular stacks — standalone Next.js, standalone Rust Axum/SQLx/Tokio/Utoipa/Jiff/Moka/Bon/Testcontainers, Moon polyglot monorepos with Go-ready toolchains, GCP Terraform setup + two-phase teardown, stack-aware hooks/auditor, multi-ecosystem upstream refresh)
> **Scope:** v2.0 — Antigravity-first polyglot project blueprint & agent skill orchestrator (Next.js/TS, Rust, Moon monorepos, GCP Terraform)
> **Repository:** `/Users/klausle/workspace/mold`

---

## 1. Problem & Core Architecture

**Problem.** Every new project requires re-explaining the same libraries, compiler flags, linter/formatter rules, folder structure, and library AI skills to coding agents — and risks duplicating skills that are already installed globally.

**Solution.** **Mold** is an Antigravity-first **Plugin** maintained in `/Users/klausle/workspace/mold`:

1. **Progressive-disclosure Skills, no global `rules/AGENTS.md`.**
   - Mold does **not** ship an always-on `rules/AGENTS.md` inside the plugin. That keeps non-Next.js repositories (Go, Rust, Terraform, legacy apps) completely unaffected and preserves Antigravity's 20k-token rules budget.
   - Antigravity sees only short skill descriptions globally and loads full playbooks/templates on demand when you ask to scaffold, extend, audit, or refresh a project.
2. **Project-level enforcement stays self-contained.**
   - Running `mold-init` in a new workspace generates a slim project `AGENTS.md`, Antigravity-native `.agents/hooks.json`, strict tool configs, and installs only the project-scoped library skills not already installed globally.
3. **Modular & polyglot by design (v2.0).**
   - Every stack is independently selectable: standalone Next.js (`--topology single --stacks nextjs`), standalone Rust (`--topology single --stacks rust`, 100% Node-free), or a **Moon** monorepo (`--topology monorepo`) combining any subset of Next.js, Rust, Go-ready toolchains, and GCP Terraform (`--terraform`).
   - Turborepo is dropped completely in favor of **Moon** (`titon.dev/moon/docs`).

---

## 2. Locked-In Decisions

| Area | Decision | Rationale / Notes |
|---|---|---|
| **Plugin activation** | Linked globally at `~/.gemini/config/plugins/mold` → `/Users/klausle/workspace/mold` | Live edits apply immediately; `check-global-skills.ts` excludes `plugin:mold` to prevent self-drift |
| **Repo topology (`mold-init`)** | **Ask per project**: single-stack (`single`) vs. **Moon** monorepo (`monorepo`, `.moon/` workspace) | Zero monorepo overhead on single-stack repos; Turborepo dropped completely |
| **Stack activation** | Modular per project: `nextjs`, `rust` (Axum/SQLx/Tokio/Utoipa+Scalar/Jiff/Moka/Bon/Testcontainers), `go` (Moon toolchain ready), plus opt-in `terraform` (GCP setup + two-phase teardown) | A standalone Rust repo contains zero Node/pnpm/Next.js/Moon files; a standalone Next.js repo contains zero Rust/Moon/Terraform files |
| **Rust baseline** | Always latest stable Rust (`rust-toolchain.toml`) & latest edition (`2024`), **named module style** (`foo.rs` + `foo/bar.rs`, `clippy::mod_module_files = "deny"`), `jiff` + `jiff-sqlx` (ban `chrono`), `bon`, `utoipa` + `utoipa-axum` + `utoipa-scalar`, `moka`, `sqlx` (`tls-rustls`), `testcontainers-modules` Postgres | Reuses global `rust-best-practices`, `rust-review`, `postgres`, `docker-build-strategies` (zero duplicates) |
| **GCP Terraform** | Opt-in `infra/gcp/` (Cloud Run v2, Artifact Registry, Secret Manager, least-privilege IAM, optional Cloud SQL) with `scripts/setup.sh`, two-phase `scripts/teardown.sh` (unlocks `deletion_protection=false`), `disable_on_destroy = false` on APIs, and offline `mock_provider` `tests/*.tftest.hcl` | Reuses global `terraform-style-guide`, `terraform-test`, `refactor-module`, and `gcloud` skills |
| **Runtime & module system** | Always **latest active Node.js LTS** (currently Node 26 LTS; never hardcode one version forever), **ESM-only** (`"type": "module"`) | Resolved at scaffold time via `engines.node` and `.nvmrc` |
| **Package manager** | **pnpm** (latest v12+, currently `12.30.1` locally) | Uses `catalog`, `minimumReleaseAge`, explicit `allowBuilds`, and pnpm 12.11+ native `skills` approvals |
| **TypeScript** | Always **latest compatible version** matched with `oxlint-tsgolint` | Strict modern config (see below) |
| **Directory layout** | Mandatory **`src/`** folder; keep repo root minimal | Single-app: `./src/...`; Turborepo: `apps/web/src/...`, `packages/*/src/...` |
| **File naming** | **kebab-case** (`file-name.ts`, `react-component.tsx`) | Enforced via oxlint `unicorn/filename-case` |
| **Coding style** | Prefer **plain functions & ES modules** over classes — **do not ban `class`** in lint. Prefer **`type` over `interface`** by default | Classes remain allowed when idiomatic. Use `interface` only for module augmentation / declaration merging (`*.d.ts`, `declare module`, `declare global`) or intentional extensible contracts / class `implements` |
| **React Compiler & Cache Components** | Always enabled: `cacheComponents: true`, `partialPrefetching: true`, `reactCompiler: true`, `experimental.turbopackRustReactCompiler: true` | Fallback: remove `experimental.turbopackRustReactCompiler`, install `babel-plugin-react-compiler`, keep `reactCompiler: true` |
| **Linter** | **oxlint** (`--type-aware --deny-warnings --format=agent`) + `oxlint-tsgolint` + `@shadcn/lint` via `jsPlugins` | Enables `nextjs`, `node`, and `vitest` (on tests) plugins, `categories.correctness`, `unicorn/filename-case`, `jsx-a11y`, `import/no-cycle`, `node/no-process-env`, `typescript/explicit-module-boundary-types`, and `no-restricted-imports` scoped to installed packages + `src/domain/**` purity |
| **Formatter** | **oxfmt** with **`sortImports`** and **`sortTailwindcss` (`functions: ["cn"]`)** | No Prettier or separate Tailwind/import sort plugins |
| **Date & Time** | Native ES2026 **`Temporal`** (`globalThis.Temporal`) | Verified on Node `26.15.1`; supported in Chrome 144+, Firefox 139+, Safari 2026, TS 6+/7 `lib`. No polyfill by default (opt-in `@js-temporal/polyfill` only if targeting legacy Safari). Ban `moment`, `date-fns`, `dayjs`, and `Date` arithmetic |

### 2.1 TypeScript Compiler Baseline

- `strict: true`
- `noUncheckedIndexedAccess: true`
- `exactOptionalPropertyTypes: true`
- `verbatimModuleSyntax: true`
- `erasableSyntaxOnly: true`
- `noImplicitOverride: true`, `noImplicitReturns: true`, `noFallthroughCasesInSwitch: true`, `noPropertyAccessFromIndexSignature: true`, `useUnknownInCatchVariables: true`, `isolatedModules: true`, `noUncheckedSideEffectImports: true`, `allowUnreachableCode: false`
- Explicit `.ts`/`.tsx` relative extension imports:
  - `allowImportingTsExtensions: true` for `noEmit: true` Next.js apps (Turbopack)
  - `rewriteRelativeImportExtensions: true` for any emitted workspace library
- Subpath imports via `package.json` `"imports": { "#/*": "./src/*" }` (**no `baseUrl`**)

### 2.2 Core vs. Opt-In Library Matrix

| Tier | Libraries | Policy |
|---|---|---|
| **Always / Core** | **Next.js** (most important), React 19, Tailwind CSS v4, `cn` (`"cn"`), `@shadcn/lint`, **React Aria** (`react-aria-components` + `react-aria`), **foxact** (re-exported via `src/lib/hooks/index.ts`), **nuqs** (`NuqsAdapter`), **next-safe-action** (selective skills — exclude `safe-action-forms`), **TanStack Form** (`@tanstack/react-form` directly + `applyServerErrors` in `#/lib/form.ts` + `components/ui/form/*`; plain React Aria `<Form>` + `useActionState` for trivial 1–3 field forms), **Zod 4** (Standard Schema), **es-toolkit** (native modern JS/TS first; do not install `lodash*`), **Vitest**, **Playwright CLI** | Standard foundation; `cn` replaces `clsx` + `tailwind-merge` (do not install); React Aria replaces `@radix-ui/*`, `@base-ui/*`, `@headlessui/*` (do not install); TanStack Form replaces `react-hook-form`, `@hookform/*`, `formik` (do not install) |
| **Opt-In** | **Turborepo** (monorepo mode), **Drizzle ORM + `drizzle-kit`** (DB projects), **Better Auth** (auth projects), **Jotai** (only when true cross-tree client-only UI state cannot live in RSC, `nuqs`, TanStack Query, or `foxact`; always inside per-request `<Provider>`), **TanStack Query v5** (client-interactive server data) | Installed only when selected by the user or justified by the app's requirements |

---

## 3. Global vs. Project Skills & MCP Matrix

### 3.1 Already Installed Globally (Do NOT Reinstall Per-Project)

| Type | Installed Globally | Role |
|---|---|---|
| **Global Skills** | `next-dev-loop`, `next-bundle-optimizer`, `next-performance` | Next.js runtime verification, bundle analysis, performance diagnostics |
| **Global Skills** | `playwright-cli` (`~/.agents/skills/playwright-cli`) | E2E / browser automation & test generation via CLI |
| **Global Skills** | `vercel-composition-patterns`, `web-design-guidelines`, `react-best-practices` (via `vercel-plugin`) | React architecture, UI/UX audit, Vercel React/Next.js performance |
| **Global Skills** | `typescript-magician`, `node`, `postgres` | TypeScript generics/strictness, Node.js, Postgres best practices |
| **Global Plugins** | `chrome-devtools-plugin` (`a11y-debugging`, etc.), `modern-web-guidance-plugin` | Accessibility & modern web standards |
| **Global MCPs & CLIs** | `next-devtools`, `chrome-devtools-mcp`, `context7`, `agent-browser`, `playwright-cli` | Framework dev-server introspection, live docs lookup, React component tree inspection (`agent-browser --enable react-devtools`) |

> **Housekeeping note:** `postgres` currently exists in both `~/.gemini/config/skills/postgres` and `~/.agents/skills/postgres`. Consider removing one copy to avoid duplication.

### 3.2 Per-Project Skills, Docs & MCP Verdicts

| Library | Project Skill / Doc Mechanism | MCP Verdict | Notes |
|---|---|---|---|
| **Next.js** | Bundled `node_modules/next/dist/docs/` + auto-managed `AGENTS.md` block (`agentRules`, default `true` in 16.5+) | Use global `next-devtools` | Pair with `agent-browser --enable react-devtools` (`react tree`, `react inspect`, `react suspense`) for dev debugging |
| **Moon (Titon)** | `npx skills add moonrepo/moon --skill debug-task -p -y` + `https://titon.dev/llms.txt` | Optional workspace `moon mcp` (stateless MCP `2026-07-28`) | Monorepo mode only; always pass `--skill debug-task`; local `.moon/cache/schemas/*.json` `$schema` pointers |
| **Rust stack** | Global `rust-best-practices`, `rust-review`, `postgres`, `docker-build-strategies` | None needed | Zero project-level duplicates; `bon-rs.com/guide/overview` and `blessed.rs/crates` tracked in `sources.json` |
| **GCP Terraform** | Global `terraform-style-guide`, `terraform-test`, `refactor-module`, `gcloud` | Global `terraform` MCP + `developer-knowledge` MCP | Zero project-level duplicates; offline `mock_provider` tests + `setup.sh` / `teardown.sh` |
| **React Aria** | `pnpm dlx skills add https://react-aria.adobe.com -p -y` | Optional (skip by default) | Doc pages also support `.md` suffixes and `llms.txt` |
| **Tailwind v4 + `cn` + `@shadcn/lint`** | `@shadcn/lint` self-guiding errors + `SETUP.md` during init | None | Configure `oxfmt` `sortTailwindcss.functions: ["cn"]` |
| **oxlint + oxfmt** | `AGENTS.md` workflow + `.agents/hooks.json` | None | `oxlint --type-aware --deny-warnings --format=agent` + `oxfmt` |
| **next-safe-action** | `pnpm dlx skills add next-safe-action/skills -p --exclude safe-action-forms -y` | None | **Exclude `safe-action-forms`** (targets banned React Hook Form). Include `safe-action-better-auth` / `safe-action-tanstack-query` only when those libs are installed |
| **es-toolkit** | `pnpm dlx skills add toss/es-toolkit -p -y` + `AGENTS.md` restraint rule | None | Use native JS/TS first (`Object.groupBy`, `Set` methods, `Array.at`, `structuredClone`); use `es-toolkit` where native TS lacks it (`debounce`, `throttle`, `chunk`, `retry`, `isEqual`, `Mutex`) |
| **foxact** | Mold reference (`ui-and-state.md`) + `src/lib/hooks/index.ts` wrapper | None | Embodies *"You might not need a global state library"* (`createContextState`, `useLocalStorage`, `noSSR` + `<Suspense>`) |
| **Jotai** | Mold state decision tree + `jotai.org/docs/guides/nextjs` | None | Opt-in only; per-request `<Provider>` |
| **nuqs** | `https://nuqs.dev/llms.txt` (per-page `.md`) | None | `NuqsAdapter` in App Router root layout |
| **TanStack Form** | `pnpm dlx @tanstack/intent@latest install` (if package ships intent) + Mold `applyServerErrors` helper (`#/lib/form.ts`) | None | Direct `@tanstack/react-form` imports + Zod 4 via Standard Schema |
| **Zod 4** | `https://zod.dev/llms.txt` + global `context7` | None | Standard Schema everywhere supported |
| **Temporal** | Native ES2026 (`globalThis.Temporal`) | None | No polyfill by default |
| **Drizzle ORM + Kit** | **pnpm 12 native skill:** `skills: { dirs: [".agents/skills"] }` + `permissions: { "drizzle-kit": { skills: true } }` (or `pnpm approve drizzle-kit`) | **Skip MCP** (use skill + CLI) | `drizzle-kit mcp` only wraps CLI commands. **Use either `pnpm approve drizzle-kit` OR `pnpm exec drizzle-kit skills`, never both** |
| **Better Auth** | `pnpm dlx skills add better-auth/skills -p -y` + `https://better-auth.com/llms.txt` (`llms-full.txt`) | **Skip MCP globally** | `https://mcp.better-auth.com/mcp` is a docs-search server only; reconsider only for complex custom Better Auth plugin work |
| **Playwright** | Global `playwright-cli` skill (already installed) | None | Always run E2E against `next build && next start` + `@axe-core/playwright`, never `next dev` |

---

## 4. Proposed Mold Plugin Layout

```text
/Users/klausle/workspace/mold/
├── SPEC.md                              # This specification & decision log
├── README.md                            # Human guide + linking instructions
├── plugin.json                          # Antigravity plugin manifest ("name": "mold")
├── sources.json                         # Upstream packages, doc URLs, skill repos, Node LTS index
├── baseline.json                        # Last reviewed upstream versions, hashes, and skill inventory
├── skills/
│   ├── mold-init/                       # Scaffold a new Next.js project (asks single vs. Turborepo)
│   │   ├── SKILL.md
│   │   ├── references/
│   │   │   ├── toolchain.md
│   │   │   ├── architecture.md
│   │   │   ├── ui-and-state.md
│   │   │   ├── data-and-forms.md
│   │   │   └── agent-harness.md
│   │   └── resources/templates/
│   │       ├── AGENTS.md.tmpl
│   │       ├── hooks.json.tmpl          # Antigravity .agents/hooks.json
│   │       ├── tsconfig.json.tmpl
│   │       ├── oxlintrc.json.tmpl
│   │       ├── oxfmt.config.ts.tmpl
│   │       ├── next.config.ts.tmpl
│   │       ├── pnpm-workspace.yaml.tmpl
│   │       ├── turbo.json.tmpl
│   │       └── src-starters/            # result.ts, cn.ts, hooks-index.ts, safe-action.ts, form.ts
│   ├── mold-add-drizzle/                # On-demand: Drizzle ORM + Kit + pnpm 12 skill + Testcontainers
│   │   └── SKILL.md
│   ├── mold-add-auth/                   # On-demand: Better Auth + skill + safe-action middleware
│   │   └── SKILL.md
│   ├── mold-audit/                      # On-demand: audit any repo against Mold + skill hygiene
│   │   └── SKILL.md
│   └── mold-refresh/                    # On-demand: upstream drift detection + best-practice review proposal
│       └── SKILL.md
└── scripts/
    ├── check-global-skills.ts           # Audits global vs. project skills (flags duplicates)
    └── check-upstream.ts                # Compares live upstream sources against baseline.json
```

---

## 5. Ecosystem Refresh System (`mold-refresh`)

Because several core tools move rapidly (`oxfmt`, `@shadcn/lint`, `cn`, `drizzle@rc`, Next.js 16.x, TypeScript/`oxlint-tsgolint`, pnpm 12 native skills), Mold includes an **on-demand, human-in-the-loop refresh workflow** (no scheduled job) so the blueprint never goes stale silently.

### 5.1 Three-Piece Architecture

1. **`sources.json` + `baseline.json`**
   - Tracks every upstream signal:
     - **Node.js LTS index:** `https://nodejs.org/dist/index.json`
     - **npm dist-tags & metadata:** `latest`, `rc`, `beta` tags for every Mold library, plus checking package metadata for **newly shipped pnpm 12 native `skills`**
     - **Official AI doc / `llms.txt` / `.md` endpoints:** HTTP status, `lastUpdated` frontmatter, and normalized content hash
     - **Official skill repositories:** latest commit / skill list (`vercel/turborepo`, `next-safe-action/skills`, `toss/es-toolkit`, `better-auth/skills`, React Aria)
     - **Local global skills inventory:** detects newly added or duplicated global skills so `mold-init` stops reinstalling anything you promote globally
2. **`scripts/check-upstream.ts`**
   - Zero-runtime-dependency Node 26+ TypeScript script (`erasableSyntaxOnly`) that runs natively via `node scripts/check-upstream.ts` in seconds.
   - Compares live upstream state against `baseline.json` and emits a structured JSON + Markdown diff report categorized by:
     - **New / Changed AI Skills or pnpm-native skills**
     - **Breaking / Major / RC transitions** (e.g., `drizzle-orm` RC → GA, `oxfmt` beta → stable)
     - **Toolchain / LTS bumps** (Node LTS, pnpm, TypeScript + `oxlint-tsgolint` alignment)
     - **Doc changes** (changed `llms.txt`, `.md` guides, or setup instructions)
     - **Global skill drift** (new global skills overlapping project skills, or duplicates)
     - **Broken / moved URLs**
3. **`skills/mold-refresh/SKILL.md` (On-Demand Only)**
   - When you ask *"run mold-refresh"*, the agent runs `check-upstream.ts`, reads every changed doc/changelog/skill repo, **and proactively re-evaluates ecosystem best practices** (e.g., experimental flags stabilizing like `turbopackRustReactCompiler`, beta/RC libraries hitting GA, libraries newly shipping pnpm 12 native skills, Next.js/Oxc/TS agent workflow updates).
   - It presents a structured **Refresh Review Proposal** covering versions, AI/pnpm-native skills, docs/configs, best practices, and global skill drift — and **waits for your explicit approval** before modifying Mold or advancing `baseline.json`.

---

## 6. Approved Project Rules

All rules below are approved for Mold v1 and enforced via generated configs, `oxlint`/`oxfmt`, `AGENTS.md`, `.agents/hooks.json`, and `mold-audit`.

### A. Security & Server/Client Boundaries

- [x] **Env var firewall (Zod direct — no extra env lib)**
  - *Rule:* Validate all environment variables with **Zod 4 directly** (no `@t3-oss/env-nextjs`), split into `src/env/server.ts` (`import "server-only"`) and `src/env/client.ts` (static `process.env.NEXT_PUBLIC_*` reads). Ban raw `process.env` everywhere outside `src/env/**`.
  - *Why:* Fails fast at build/boot on missing or malformed config, prevents accidental secret leakage into client bundles, and avoids an unnecessary dependency.
  - *Enforcement:* oxlint `node/no-process-env` rule (override allows `**/src/env/**/*.ts`, root `*.config.{ts,mjs,js}`, `scripts/**/*`, and `e2e/**/*.{ts,tsx}`).
- [x] **Mandatory `import "server-only"` + DTO boundary**
  - *Rule:* Every module under `src/server/**` and `src/features/*/server/**` starts with `import "server-only"`. Never pass raw DB rows directly from RSC to `"use client"` components; project to explicit serializable DTOs.
  - *Why:* Prevents accidental server code or sensitive columns (tokens, hashes, internal IDs) from crossing into client bundles.
  - *Enforcement:* oxlint boundary/import rules + code review / `mold-audit`.
- [x] **Action-level authorization (never rely on `proxy.ts` alone)**
  - *Rule:* Every mutation checks authentication and resource ownership inside `authedAction` middleware and server queries; `proxy.ts` handles only optimistic routing and security headers/CSP.
  - *Why:* `proxy.ts` is not a sufficient security boundary for Server Actions or data mutations.
  - *Enforcement:* `AGENTS.md` + `next-safe-action` `authedAction` template.
- [x] **XSS / injection bans**
  - *Rule:* Ban `dangerouslySetInnerHTML`, `eval`, `new Function`, and unvalidated dynamic `href` schemes.
  - *Why:* Eliminates the most common client-side XSS and code-injection classes.
  - *Enforcement:* oxlint security rules.

### B. Next.js App Router & React Compiler

- [x] **No generic barrel files (`index.ts` re-export dumps)**
  - *Rule:* Avoid `index.ts` re-export barrels except explicit curated facades (like `src/lib/hooks/index.ts`).
  - *Why:* Keeps Turbopack builds fast, tree-shaking reliable, and avoids circular dependencies.
  - *Enforcement:* `AGENTS.md` + `import/no-cycle` in oxlint.
- [x] **No manual `useMemo` / `useCallback` / `React.memo` by default**
  - *Rule:* Let the Rust React Compiler own memoization. Manual memoization requires an explicit justifying comment.
  - *Why:* Removes boilerplate and avoids stale-dependency bugs that conflict with compiler optimization.
  - *Enforcement:* `AGENTS.md` + `mold-audit`.
- [x] **Strict `useEffect` discipline ("You Might Not Need an Effect")**
  - *Rule:* Never use `useEffect` for derived state, data fetching, hydration-mismatch band-aids, or resetting state on prop change. Use derived values, `key` props, RSC, TanStack Query, or `foxact` `useSyncExternalStore` / `noSSR()` instead.
  - *Why:* Prevents waterfalls, double-renders, and subtle hydration bugs.
  - *Enforcement:* `AGENTS.md` + code review.
- [x] **Explicit `<Suspense>` boundaries**
  - *Rule:* Wrap async RSC reads, `useSearchParams`/`nuqs` readers, and `foxact` `noSSR()` components in intentional `<Suspense>` fallbacks.
  - *Why:* Required for Cache Components (`'use cache'`) and predictable streaming/loading UX.
  - *Enforcement:* `AGENTS.md` + Next.js build/runtime diagnostics.
- [x] **Targeted cache tags over `revalidatePath("/")`**
  - *Rule:* Mutations invalidate via typed cache-tag helpers (`revalidateTag` / `updateTag`), never broad path wipes.
  - *Why:* Preserves granular caching and predictable revalidation behavior.
  - *Enforcement:* `AGENTS.md` + `src/lib/safe-action.ts` pattern.

### C. TypeScript & Agent Guardrails

- [x] **Zero type/lint escapes**
  - *Rule:* Ban `any`, `!` (non-null assertion), `as unknown as`, `@ts-ignore`, and bare `@ts-expect-error` / `oxlint-disable` without an explicit reason comment.
  - *Why:* Stops agents from silencing real bugs to make checks green.
  - *Enforcement:* oxlint type-aware rules (`--deny-warnings`).
- [x] **Explicit return types on public boundaries**
  - *Rule:* Require explicit return types on exported functions in `src/domain/**`, `src/lib/**`, `queries.ts`, and `actions.ts`.
  - *Why:* Speeds up TypeScript typechecking and prevents accidental leaking of internal/ORM types.
  - *Enforcement:* oxlint `typescript/explicit-module-boundary-types` rule scoped to boundary paths (`**/src/domain/**/*.ts`, `**/src/lib/**/*.ts`, `**/src/features/*/queries.ts`, `**/src/features/*/actions.ts`).
- [x] **Discriminated unions + exhaustive `switch`**
  - *Rule:* Prefer tagged unions over multi-boolean state flags (`isLoading`/`isError`/`data`); enforce exhaustive `switch` checks for `Result<T, E>` and union states.
  - *Why:* Makes impossible states unrepresentable and catches unhandled error variants at compile time.
  - *Enforcement:* oxlint `switch-exhaustiveness-check`.
- [x] **Pure `src/domain/**` layer**
  - *Rule:* Zero imports from `react`, `next`, `drizzle-orm`, or `src/server/**` inside `src/domain/**`.
  - *Why:* Keeps business logic portable, fast to unit-test, and cleanly decoupled for future v2 Go/service extraction.
  - *Enforcement:* oxlint `no-restricted-imports` override for `**/src/domain/**/*.ts` (installed non-domain packages; `mold-add-drizzle` adds `drizzle-orm`).
- [x] **Prefer `type` over `interface`**
  - *Rule:* Default to `type` aliases for object shapes, props, DTOs, and domain models. Use `interface` only when required or intentionally needed: module augmentation / global declaration merging (`*.d.ts`, `declare module`, `declare global`), or intentional extensible contracts / class `implements` hierarchies.
  - *Why:* `type` aliases are closed (no accidental declaration merging), have implicit index-signature compatibility with `Record<string, unknown>`, and stay consistent with unions, intersections, and `z.infer<>`.
  - *Enforcement:* oxlint `"typescript/consistent-type-definitions": ["error", "type"]` (disabled for `**/*.d.ts`; justified inline disable allowed for rare non-`.d.ts` declaration merging or extensible contracts).
- [x] **No `console.*` in app source**
  - *Rule:* Ban `console.*` in `src/**` (permitted in `scripts/**` and tests).
  - *Why:* Prevents stray debug logs and prepares cleanly for structured logging in v2 (§3.4).
  - *Enforcement:* oxlint `no-console`.

### D. Dependency & Monorepo Hygiene

- [x] **Exact-pin unstable packages + pnpm supply-chain lock**
  - *Rule:* Pin all `0.x`, `beta`, and `rc` dependencies (`cn`, `@shadcn/lint`, `foxact`, `oxfmt`, `drizzle-orm`, `drizzle-kit`) exactly. Enable pnpm `minimumReleaseAge` and an explicit `allowBuilds` allowlist; centralize shared versions in `pnpm-workspace.yaml` `catalog`.
  - *Why:* Reduces breakage from rapid minor/RC churn and supply-chain regressions.
  - *Enforcement:* `pnpm-workspace.yaml` template + `mold-audit`.
- [x] **Dead-code gate (`knip`)**
  - *Rule:* Run `knip` inside `pnpm verify` to detect unused files, exports, and dependencies left behind by agents.
  - *Why:* Keeps generated repos lean as features evolve.
  - *Enforcement:* `package.json` `verify` script.
- [x] **No cross-feature or cross-package deep imports**
  - *Rule:* Features never import another feature's internals (`src/features/a` cannot import `src/features/b/*`; shared code moves to `src/domain/`, `src/lib/`, or `src/components/ui/`). In Turborepo monorepos, packages import only via declared `package.json` `exports`.
  - *Why:* Keeps feature boundaries clean and Turborepo caching accurate.
  - *Enforcement:* oxlint import rules + `package.json` `exports`.

### E. Agent Workflow & Verification

- [x] **Test integrity guard**
  - *Rule:* Agents must never weaken `expect(...)` assertions, delete tests, or add `.skip`/`.only`/`test.fixme` to make tests pass without explicit user approval (`TEST-INTENT: <reason>`).
  - *Why:* Prevents false-green loops (especially during E2E healing).
  - *Enforcement:* `AGENTS.md` + optional CI diff check.
- [x] **Two-tier verification loop**
  - *Rule:* During iteration run `pnpm verify:fast` (typecheck + lint + changed unit tests) + runtime checks (`next-dev-loop` / `agent-browser` React introspection). Before declaring a task done, run full `pnpm verify` (format check + typecheck + lint + `knip` + tests + `next build` + Playwright E2E with axe against `next start`).
  - *Why:* Keeps inner loops fast while proving production readiness before handoff.
  - *Enforcement:* `.agents/hooks.json` (`PostToolUse` + `Stop` guarded by `continuationActive`) + `AGENTS.md`.
- [x] **Ask vs. Decide boundary**
  - *Rule:* Encode explicit rules in generated `AGENTS.md` specifying what agents may do autonomously vs. what requires user sign-off (adding new dependencies, opting into Drizzle/Better Auth/Jotai, destructive DB migrations, breaking public route/API changes).
  - *Why:* Prevents silent stack drift and risky irreversible actions.
  - *Enforcement:* `AGENTS.md`.

---

## 7. Open Decisions & Roadmap

### Decisions Complete (v1.1)
- [x] All candidate rules in **Section 6** approved (env var firewall switched to **Zod 4 directly**, no `@t3-oss/env-nextjs`).
- [x] `mold-refresh` is **on-demand only** (no scheduled job) and checks versions, docs, global skill drift, and ecosystem best practices before proposing edits.

### v1 Implementation
- [x] Author plugin manifest (`plugin.json`), `README.md`, `sources.json`, and `baseline.json` in `/Users/klausle/workspace/mold`.
- [x] Author `skills/mold-init/` (with references & templates), `mold-add-drizzle`, `mold-add-auth`, `mold-audit`, and `mold-refresh`.
- [x] Author and smoke-test `scripts/check-global-skills.ts` and `scripts/check-upstream.ts` (native Node 26+ TypeScript with `erasableSyntaxOnly` + `pnpm typecheck`).

### Post-v1 / Later
- [x] Link `/Users/klausle/workspace/mold` into Antigravity (`~/.gemini/config/plugins/mold`).
- [ ] Optional `CLAUDE.md` (`@AGENTS.md`) shim if cross-agent interoperability is needed.
- [x] **v2:** Next.js + Go BFF (`mold-go`) and platform services from §3.4 (logging, tracing, Sentry, flags, email, storage, rate-limit, CSP).
