---
name: mold-init
description: >-
  Scaffolds and configures a new Mold v2.0 project — standalone Next.js (TypeScript),
  standalone Rust (Axum/SQLx/Tokio/Utoipa/Jiff/Moka/Bon/Testcontainers), or a Moon
  polyglot monorepo combining Next.js, Rust, Go-ready toolchains, and optional GCP
  Terraform (setup + teardown) — with global-skill deduplication and stack-aware
  Antigravity hooks. Use when initializing, bootstrapping, or setting up a new project
  with Mold.
---

# mold-init

Initialize a new project following **Mold v2.0** standards. Every stack is modular — never scaffold Next.js, Moon, Rust, or Terraform unless selected. Reuse globally installed skills without duplication, run the deterministic scaffolder (`scripts/scaffold.ts`), and verify before handoff.

## Steps

### 1. Confirm topology, stack(s), and opt-ins (ask first)

Before writing files, ask the user:
1. **Repository topology:**
   - **Single-stack repo** (`--topology single`, no Moon overhead) **or**
   - **Moon monorepo** (`--topology monorepo`, `.moon/` workspace — Turborepo is dropped completely)?
2. **Active stack(s):**
   - **Next.js App Router + TypeScript** (`nextjs`)
   - **Rust backend** (`rust` — Axum, SQLx, Tokio, Utoipa + Scalar, Jiff, Moka, Bon, Testcontainers Postgres)
   - **Both** (`nextjs,rust` — requires Moon monorepo; optional `go` toolchain block also supported)
3. **Optional modules:**
   - **GCP Terraform (`--terraform`):** Cloud Run v2 + Artifact Registry + Secret Manager + optional Cloud SQL + setup/teardown scripts + mock `.tftest.hcl` tests?
   - *(Only if `nextjs` is selected):* **Drizzle ORM** (`--drizzle`), **Better Auth** (`--auth`), or **TanStack Query v5** (`--query`)? Do **not** install Jotai up front.

### 2. Run the deterministic scaffolder

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run `scripts/scaffold.ts` with only the chosen flags:

```bash
# Example A: Standalone Next.js app (zero Rust, zero Moon, zero Terraform)
node <mold-root>/scripts/scaffold.ts --target . --topology single --stacks nextjs --install --skills

# Example B: Standalone Rust backend + GCP Terraform (zero Node/pnpm, zero Next.js, zero Moon)
node <mold-root>/scripts/scaffold.ts --target . --topology single --stacks rust --terraform

# Example C: Polyglot Moon monorepo (Next.js + Rust + GCP Terraform)
node <mold-root>/scripts/scaffold.ts --target . --topology monorepo --stacks nextjs,rust --terraform --install --skills
```

What `scaffold.ts` does deterministically:
- **Next.js stack (`nextjs`):** Detects active Node LTS + pnpm 12, writes `.nvmrc`, `package.json` (`"type": "module"`, `"imports": { "#/*": "./src/*" }`, `catalog:` refs), `pnpm-workspace.yaml` (`minimumReleaseAge: 1440`, `allowBuilds`, exact-pinned `0.x`/`rc` catalog), Oxlint (`@shadcn/lint`), Oxfmt, strict TS, Next.js 16.5 (`cacheComponents: true`, `reactCompiler: true`), starters, and 3 golden React Aria UI primitives (unless `--minimal`).
- **Rust stack (`rust`):** Writes `rust-toolchain.toml`, `Cargo.toml` (`edition = "2024"`, `clippy::mod_module_files = "deny"` banning `mod.rs`), `clippy.toml`, `deny.toml`, `Dockerfile`, `migrations/0001_init.sql`, named-module `src/*` starters (`axum`, `sqlx`, `jiff`, `jiff-sqlx`, `utoipa`, `utoipa-axum`, `utoipa-scalar`, `moka`, `bon`, `thiserror`, `anyhow`, `tracing`, `secrecy`), Testcontainers Postgres integration test in `tests/api_postgres.rs`, and `.githooks/` (in standalone mode).
- **Moon monorepo (`monorepo`):** Writes `.moon/workspace.yml`, `.moon/toolchains.yml`, `.moon/tasks/*.yml` (only for active stacks), `.prototools`, `.dockerignore`, and per-project `moon.yml` files. Installs `@moonrepo/cli` when JS/pnpm is present and installs `moonrepo/moon --skill debug-task` only if not already global.
- **GCP Terraform (`--terraform`):** Writes `infra/gcp/` (`terraform.tf`, `providers.tf`, `variables.tf`, `locals.tf`, `main.tf`, `outputs.tf`, `terraform.tfvars.example`, `scripts/{setup,teardown}.sh`, and offline `mock_provider` `tests/*.tftest.hcl`).
- **Harness:** Composes a lean, stack-specific `AGENTS.md` and stack-aware `.agents/hooks/{post-edit,on-stop}.ts`.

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

### 4. Verify before handoff

1. Run the stack-appropriate fast check:
   - Moon monorepo: `moon run :verify-fast` (or `pnpm verify:fast`)
   - Standalone Next.js: `pnpm format && pnpm verify:fast`
   - Standalone Rust: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --lib --bins`
   - If `--terraform`: `cd infra/gcp && terraform fmt -check -recursive && terraform init -backend=false -input=false && terraform validate && terraform test`
2. Run `node <mold-root>/scripts/audit-project.ts --project .` and confirm **zero** Critical/Recommended findings and **zero** global/project skill overlaps.
3. Report: chosen topology/stacks, pinned versions, installed project skills vs. reused global skills, and verification output.
