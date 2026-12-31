# Mold — Specification & Decision Log (v3.0)

> **Status:** Approved v3.0 · 2026-12-31 (**100% Antigravity-only**, **100% native Rust CLI**, TS `no-unsafe-*` & Rust `undocumented_unsafe_blocks`, Vitest AI testing rules & `restoreMocks`, build-time OpenAPI → TS `packages/contracts/`, opt-in local dev `compose.yaml`, isolated `mold-auditor` subagent, opt-in `PreToolUse` safety hooks with Loom coexistence, zero-command agent inference, `mold add`, `mold upgrade`, Moon monorepos, GCP Terraform; Go remains in `ROADMAP.md`)
> **Repository:** `/Users/klausle/workspace/mold`

---

## 1. Problem & Core Architecture

**Problem.** Every new project requires re-explaining the same libraries, compiler flags, linter/formatter rules, folder structure, and library AI skills — and risks duplicating global skills or forcing unused dependencies (like Node.js in a Rust repo or Postgres in a stateless API).

**Solution.** **Mold** is an **Antigravity-only** Plugin maintained in `/Users/klausle/workspace/mold`:

1. **Progressive-disclosure Skills, zero global `rules/AGENTS.md` or global `hooks.json`.**
   - Keeps unrelated repositories untouched and preserves Antigravity's `20,000`-token rules budget.
2. **100% Native Rust Toolchain (`bin/mold`).**
   - Mold itself has zero `package.json`, zero `pnpm-lock.yaml`, and zero `node_modules/`.
   - `bin/mold` auto-compiles `target/release/mold` silently on first use or after source edits, then executes in ~1ms — powering `init`/`scaffold`, `add`, `upgrade`, `audit`, `check-skills`, `check-upstream`, `hook`, and `smoke-test`.
   - Generated `.agents/hooks.json` calls `bin/mold hook {post-edit,on-stop}` directly (<2ms, **zero Node.js dependency** across all stacks, failing open cleanly if `mold` is absent).
3. **Zero-Command, Agent-Decided Modularity.**
   - Users describe what they are building in plain English (or click a single `(Recommended)` Antigravity `ask_question` card when vague).
   - Every stack and heavy capability is modular: standalone Next.js (`single`), standalone Rust (`single`, 100% Node-free & stateless by default), or a **Moon** monorepo (`monorepo`, Turborepo dropped completely), plus opt-in GCP Terraform.
   - Mid-project features promote opt-in capabilities cleanly via `mold add <capability>`.

---

## 2. Locked-In Decisions

| Area | Decision | Rationale / Notes |
|---|---|---|
| **Target agent** | **Antigravity-only** (`~/.gemini/config/`, `.agents/`, `-a antigravity`, exact `24,000`-byte `AGENTS.md` cap, 3 `suggestedPrompts`) | No `CLAUDE.md`, `.cursor/`, `.codex/`, or multi-agent shims; `mold audit` flags stray non-Antigravity agent files as `hygiene` |
| **Plugin activation** | Symlinked at `~/.gemini/config/plugins/mold` → `/Users/klausle/workspace/mold` | Live edits apply immediately; `bin/mold` auto-rebuilds if `src/` or `Cargo.toml` changes; `check-skills` excludes `plugin:mold` |
| **Repo topology** | **Agent-inferred** (or 1-click `ask_question`): `single` vs. **Moon** `monorepo` (`.moon/` workspace) | Zero monorepo overhead on single-stack repos; Turborepo dropped completely |
| **Supported stacks (v3.0)** | `nextjs`, `rust`, plus opt-in `contracts`, `compose`, `terraform` (Go is deferred to [ROADMAP.md](./ROADMAP.md)) | Standalone Rust has zero Node/pnpm/Next.js/Moon files; standalone Next.js has zero Rust/Moon/Terraform files |
| **Rust baseline** | Latest stable Rust (`rust-toolchain.toml`, `edition = "2024"`), **named modules** (`clippy::mod_module_files = "deny"`, zero `mod.rs`), stateless core (`axum`, `tokio`, `tower-http`, `utoipa` + Scalar, `jiff`, `bon`, `thiserror`, `anyhow`, `tracing`, `secrecy`, `uuid` v7) | **Opt-in (agent-decided):** `--rust-db` (`sqlx` `tls-rustls` + `jiff-sqlx` + `migrations/` + `testcontainers-modules`), `--rust-cache` (`moka::future::Cache`). Reuses global `rust-best-practices`, `rust-review`, `postgres`, `docker-build-strategies` |
| **GCP Terraform** | Opt-in `infra/gcp/` (Cloud Run v2, Artifact Registry, least-privilege IAM, conditional Secret Manager `database_url` & Cloud SQL) with `scripts/setup.sh`, two-phase `scripts/teardown.sh`, `disable_on_destroy = false`, offline `mock_provider` `tests/*.tftest.hcl` | Reuses global `terraform-style-guide`, `terraform-test`, `refactor-module`, `gcloud` |
| **Node & pnpm (Next.js)** | Latest active Node.js LTS, ESM-only (`"type": "module"`), pnpm 12+ (`catalog`, `minimumReleaseAge: 1440`, explicit `allowBuilds`, global `skills.dirs`) | Exact-pin all `0.x`, `beta`, and `rc` dependencies |
| **TypeScript & Oxc** | Latest TS aligned with `oxlint-tsgolint`; `oxlint --type-aware --deny-warnings --format=agent` + `@shadcn/lint`; `oxfmt` (`sortImports` + `sortTailwindcss` `functions: ["cn"]`) | Mandatory `src/`, kebab-case filenames, `#/*` subpath imports (no `baseUrl`), explicit `.ts`/`.tsx` extensions, `type` over `interface`, native ES2026 `Temporal` |
| **React Compiler & Cache Components** | `cacheComponents: true`, `partialPrefetching: true`, `reactCompiler: true`, `experimental.turbopackRustReactCompiler: true` | Avoid `export const dynamic = "force-dynamic"` under `cacheComponents: true` (runtime incompatibility) |

### 2.1 Next.js Core vs. Agent-Decided Capabilities

| Tier | Libraries | Policy |
|---|---|---|
| **Always Core** | **Next.js 16.5**, React 19, Tailwind CSS v4, `cn`, `@shadcn/lint`, **React Aria** (`react-aria-components` + `react-aria`), **`es-toolkit`** (native JS/TS first), **`foxact`** (`#/lib/hooks/index.ts`), **`next-safe-action`** (exclude `safe-action-forms`), **TanStack Form** (`@tanstack/react-form` + `#/lib/form.ts`), **Zod 4** (direct env firewall), **Vitest**, **Playwright** + `@axe-core/playwright`, **`knip`**, **Lefthook** | Always installed in every Next.js scaffold; `--no-ui-starters` skips only the 3 sample UI files while keeping `knip` green |
| **Recommended (Agent-Decided)** | **`nuqs`** (`NuqsAdapter`) | Agent enables `--nuqs` by default for interactive apps, SaaS, dashboards, search/filters/tabs; omits only for static/marketing sites; promotable later via `mold add nuqs` |
| **Opt-In (Agent-Decided)** | **Drizzle ORM + `drizzle-kit`** (`drizzle`), **Better Auth** (`auth`), **TanStack Query v5** (`query`), **Jotai** (manual opt-in only, per-request `<Provider>`) | Installed only when inferred or requested; promotable later via `mold add <capability>` |

---

## 3. Antigravity Global vs. Project Skills Matrix

- **Global skills scanned from `~/.gemini/config/skills/`, `~/.gemini/config/plugins/*/skills/`, and `~/.gemini/config/{skills,plugins}.json`** (never duplicated into `.agents/skills/`):
  - Next.js / React / UI: `next-dev-loop`, `next-bundle-optimizer`, `next-performance`, `playwright-cli`, `vercel-composition-patterns`, `web-design-guidelines`, `react-best-practices`, `a11y-debugging`, `modern-web-guidance`.
  - TS / Node / DB: `typescript-magician`, `node`, `postgres`.
  - Rust / Docker: `rust-best-practices`, `rust-review`, `docker-build-strategies`.
  - Terraform / GCP: `terraform-style-guide`, `terraform-test`, `refactor-module`, `gcloud`.
- **Project-only skills (always installed with `-a antigravity -p -y`):**
  - Moon monorepo: `moonrepo/moon --skill debug-task -a antigravity -p -y`
  - Next.js: `https://react-aria.adobe.com`, `next-safe-action/skills --exclude safe-action-forms`, `toss/es-toolkit --skill guide --skill migrate --skill recommend`
  - Auth: `better-auth/skills` (no Better Auth MCP)
  - Drizzle: `pnpm approve drizzle-kit` (pnpm 12 native skill, no Drizzle MCP)

---

## 4. Mold Plugin Layout (v3.0 — 100% Rust Toolchain)

```text
/Users/klausle/workspace/mold/
├── bin/mold                             # Auto-rebuilding POSIX launcher (<1ms fast path)
├── Cargo.toml · Cargo.lock              # Native Rust CLI (Edition 2024, zero Node dep)
├── rust-toolchain.toml · clippy.toml · deny.toml
├── plugin.json                          # Antigravity manifest (3 suggestedPrompts)
├── README.md · SPEC.md · ROADMAP.md · CHANGELOG.md
├── sources.json · baseline.json
├── src/
│   ├── main.rs · lib.rs · cli.rs · paths.rs · commands.rs
│   └── commands/{scaffold,add,upgrade,audit,check_skills,check_upstream,hook,smoke_test}.rs
└── skills/
    ├── mold-init/                       # Zero-command inference + references + templates
    ├── mold-add-rust/                   # Stateless Rust core + opt-in rust-db / rust-cache
    ├── mold-add-terraform/              # GCP Terraform setup + two-phase teardown
    ├── mold-add-drizzle/                # Drizzle ORM + pnpm 12 native skill
    ├── mold-add-auth/                   # Better Auth + authedAction
    ├── mold-audit/                      # Stack-auto-detecting auditor
    └── mold-refresh/                    # On-demand upstream drift & best-practice review
```

---

## 5. Approved Project Rules

All rules enforced via generated configs, `oxlint`/`oxfmt`, `cargo clippy` / `deny.toml`, `terraform test`, `AGENTS.md`, native `bin/mold hook`, and `mold audit`:
- **Security & Boundaries:** Direct Zod 4 env firewall (`src/env/{server,client}.ts`, restrict raw `process.env` elsewhere); mandatory `import "server-only"` + explicit DTO boundaries; action-level authz (`authedAction` fails closed until `mold-add-auth`); XSS/injection rules in Oxlint.
- **Next.js & React Compiler:** No generic `index.ts` barrels; no unjustified manual `useMemo`/`useCallback`/`React.memo`; strict `useEffect` discipline; explicit `<Suspense>` boundaries; targeted cache tags (`revalidateTag`/`updateTag`); no `export const dynamic = "force-dynamic"` under `cacheComponents: true`.
- **TypeScript & Rust Guardrails:** Zero type/lint escapes (explicit & implicit `any` via `no-unsafe-*`, `!`, `unwrap()` outside tests, `unsafe_code = "forbid"` + `undocumented_unsafe_blocks` / `multiple_unsafe_ops_per_block` + `// SAFETY:`) configured via Oxlint & Clippy; explicit public return types on boundaries; discriminated unions + exhaustive `switch`; pure `src/domain/**`; `type` over `interface`; named Rust modules (`clippy::mod_module_files = "deny"`); native `Temporal` / `jiff` as default date/time APIs (no hard library/crate bans).
- **Dependency & Monorepo Hygiene:** Exact-pin `0.x`/`beta`/`rc` packages; `minimumReleaseAge: 1440` (aligned with 24h quarantine in `mold check-upstream`); `knip` dead-code gate; Moon tag relationships (`frontend`, `backend`, `infra`); zero cross-feature deep imports.
- **Antigravity Workflow:** Test integrity guard (`TEST-INTENT:` required to weaken/skip tests); two-tier verification loop (`verify:fast` + full `verify`); Ask vs. Decide boundary; progressive `mold add <capability>` promotion.
