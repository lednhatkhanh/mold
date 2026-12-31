---
name: mold-init
description: >-
  Scaffolds and configures a new Mold v3.1 project — standalone Next.js (TypeScript),
  standalone Rust (Axum/Tokio/Utoipa/Jiff/Bon, with opt-in Postgres & Moka), or a
  Moon polyglot monorepo combining Next.js, Rust, OpenAPI->TS contracts, local Compose,
  and optional GCP Terraform — with Antigravity-only skill deduplication, native Rust
  hooks (plus opt-in PreToolUse safety guards), and agent-decided opt-ins.
  Use when initializing, bootstrapping, or setting up a new Next.js, Rust, or Moon monorepo project (even if Mold is not mentioned).
---

# mold-init

Initialize a new project following **Mold v3.1** standards (100% **Antigravity-only**, zero manual CLI commands required from the user). Every stack is modular — never scaffold Next.js, Moon, Rust, Postgres, Moka, Compose, Contracts, or Terraform unless selected or inferred.

## Steps

### 1. Infer topology, stack(s), and opt-ins automatically (minimize questions)

Read the user's prompt (and any existing README / PRD / spec in the workspace) and apply Mold's **Capability Inference Matrix**:

| Decision | Default / Rule |
|---|---|
| **Topology** | **1 stack** (`nextjs` alone or `rust` alone) → `--topology single` (zero Moon overhead). **2+ stacks/apps** → `--topology monorepo` (Moon). |
| **Next.js Core** | Always required: Next.js, React 19, Tailwind v4, `cn`, `@shadcn/lint`, React Aria, **`es-toolkit`**, **`foxact`** (`#/lib/hooks/index.ts`), `next-safe-action`, `@tanstack/react-form`, Zod 4 env firewall, Oxlint, Oxfmt, Vitest, Playwright, `knip`, `lefthook`. |
| **Next.js `nuqs`** (`--nuqs`) | **Recommended — Agent decides:** Enable `--nuqs` automatically for interactive apps, dashboards, SaaS, search/filters/tabs/pagination. Omit only for pure static/marketing/docs sites with zero URL query state. |
| **Next.js opt-ins** | `--drizzle` when Next.js directly owns a Postgres DB (not when a Rust backend owns it); `--auth` when login/users/accounts/teams/roles are needed; `--query` when live polling/infinite lists/client cache sync are needed. Never install Jotai up front. |
| **Rust Core** | Always required: `axum`, `tokio`, `tower-http`, `utoipa` + `utoipa-axum` + `utoipa-scalar` (`/docs`), `jiff`, `bon`, `thiserror`, `anyhow`, `tracing`, `secrecy`, `uuid` v7. Boots immediately with **zero `DATABASE_URL`**. |
| **Rust opt-ins** | **Agent decides:** Enable `--rust-db` (`sqlx` Postgres + `jiff-sqlx` + `migrations/` + Testcontainers) only when the service persists relational data; omit for stateless proxies, webhooks, gateways, or compute workers. Enable `--rust-cache` (`moka::future::Cache`) only for read-heavy lookup/upstream/token caching. |
| **GCP Terraform** (`--terraform`) | Enable when deploying to GCP / Cloud Run / Cloud SQL. Automatically gates Secret Manager `database_url` on whether a DB is active. |
| **Contracts** (`--contracts`) | **Recommended — Opt-in:** Enable automatically in Moon `nextjs,rust` monorepos so `services/api` exports OpenAPI JSON at build time (zero DB) and `packages/contracts/` generates a zero-runtime-dep native `fetch` TypeScript client via Orval (100% TypeScript 7 Go native) for `apps/web`. |
| **Local Compose** (`--compose`, `--redis`) | Enable when `--rust-db`, `--drizzle`, or Redis/Valkey local development is needed. Emits canonical `compose.yaml` (pinned tags + healthchecks) and `.env.example`. |
| **Safety Hooks** (`--safety-hooks`) | Opt-in `PreToolUse` hook (`pre-tool-safety-guard`) in `.agents/hooks.json` asking for confirmation before destructive `terraform destroy`, `drizzle-kit drop`, `sqlx migrate revert`, `docker compose down -v`, or (when Loom's `.agents/workflow.json` is absent) `git push --force` / `git reset --hard`. `mold add safety-hooks` merges non-destructively with custom hooks like Loom's `loom-git-guard`. Ships disabled by default. |

- **If the user already described what they are building** (e.g., *"Create a stateless Rust webhook proxy on Cloud Run"* or *"Build a Next.js SaaS task tracker with login and Postgres"*): state the inferred blueprint in 2–3 concise lines and proceed directly to Step 2.
- **If the prompt is vague** (e.g., *"Initialize this project with mold"* with no app description): use Antigravity's native **`ask_question`** tool with at most 2 compact multiple-choice questions (putting `(Recommended)` first) so the user can confirm in 1 click without typing flags.

### 2. Run the native Rust scaffolder (`bin/mold`)

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run `<mold-root>/bin/mold init` (auto-compiles the native Rust binary silently on first run, then executes in ~1ms):

```bash
# Example A: Interactive Next.js app (single repo, nuqs enabled)
<mold-root>/bin/mold init --target . --topology single --stacks nextjs --nuqs --install --skills

# Example B: Stateless Rust API + GCP Terraform (100% Node-free, zero DB)
<mold-root>/bin/mold init --target . --topology single --stacks rust --terraform

# Example C: Polyglot Moon monorepo (Next.js + nuqs + Rust API with Postgres & Moka + Contracts + Compose + GCP Terraform)
<mold-root>/bin/mold init --target . --topology monorepo --stacks nextjs,rust --nuqs --rust-db --rust-cache --contracts --compose --terraform --install --skills
```

Read focused references only if customizing Next.js/TS defaults:
- [references/toolchain.md](./references/toolchain.md)
- [references/architecture.md](./references/architecture.md)
- [references/ui-and-state.md](./references/ui-and-state.md)
- [references/data-and-forms.md](./references/data-and-forms.md)
- [references/agent-harness.md](./references/agent-harness.md)

### 3. Wire requested opt-in modules

- **If Drizzle requested (`nextjs`):** follow `mold-add-drizzle`.
- **If Better Auth requested (`nextjs`):** follow `mold-add-auth`.
- **If standalone Rust:** optionally enable `.githooks` via `git config core.hooksPath .githooks`.
- **Mid-project promotion later:** whenever a new feature later needs `nuqs`, `drizzle`, `auth`, `query`, `rust-db`, `rust-cache`, `contracts`, `compose`, `terraform`, or `safety-hooks`, run `<mold-root>/bin/mold add <capability> --target . --install` instead of hand-editing versions or boilerplate.

### 4. Verify before handoff

1. Run the stack-appropriate fast check:
   - Moon monorepo: `moon run :verify-fast` (or `pnpm verify:fast`)
   - Standalone Next.js: `pnpm format && pnpm verify:fast`
   - Standalone Rust: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --lib --bins`
   - If `--terraform`: `cd infra/gcp && terraform fmt -check -recursive && terraform init -backend=false -input=false && terraform validate && terraform test`
2. Run `<mold-root>/bin/mold audit --project .` and confirm **zero** Critical/Recommended findings and **zero** global/project skill overlaps.
3. Report: chosen topology/stacks, inferred opt-ins, installed Antigravity project skills vs. reused global skills, and verification output.
