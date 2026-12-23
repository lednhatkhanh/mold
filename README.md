# Mold

**Stop re-explaining your stack to AI coding agents.**

Mold is an Antigravity-first **polyglot** plugin (v2.0) that deterministically scaffolds, audits, and refreshes:
- **Standalone Next.js (App Router + TypeScript)** repos (zero Rust, zero Moon, zero Terraform)
- **Standalone Rust backend** repos (`axum`, `sqlx`, `tokio`, `utoipa` + Scalar, `jiff` + `jiff-sqlx`, `moka`, `bon`, `testcontainers` Postgres, Edition `2024`, named module layout banning `mod.rs` — **100% Node-free**)
- **Moon (`titon.dev/moon`) polyglot monorepos** combining any mix of Next.js, Rust, Go-ready toolchains, and GCP Terraform (**Turborepo dropped completely**)
- **Opt-in GCP Terraform (`infra/gcp/`)** with Cloud Run v2, Artifact Registry, Secret Manager, optional Cloud SQL Postgres, offline `mock_provider` `.tftest.hcl` unit tests, and deterministic **setup + two-phase teardown** workflows

All with **zero global rule pollution** (progressive-disclosure Skills only) and **zero duplicate skills** (scans your global skills before installing any project-scoped skill).

---

## Modular Stack Matrix (v2.0)

| Layer | Choice | Highlights |
|---|---|---|
| **Monorepo (Opt-in)** | **Moon** (`titon.dev/moon`) + **Proto** (`.prototools`) | `.moon/workspace.yml`, `.moon/toolchains.yml`, scoped `.moon/tasks/*.yml` inheritance, tag constraints (`frontend`, `backend`, `infra`), local `.moon/cache/schemas/*.json`, `moon docker` ready, `moonrepo/moon --skill debug-task` |
| **Next.js / TS Stack** | Latest Node LTS, **pnpm 12+**, **Next.js 16.5**, **Oxlint** + **`@shadcn/lint`**, **Oxfmt**, **React Aria**, **Tailwind v4**, **TanStack Form**, **Zod 4**, **`nuqs`**, **`next-safe-action`**, **Temporal**, **`es-toolkit`**, **Vitest**, **Playwright** | `cacheComponents: true`, `reactCompiler: true`, strict TS (`.ts`/`.tsx` imports, `erasableSyntaxOnly`, `type` over `interface`), direct Zod 4 env firewall, opt-in Drizzle / Better Auth / TanStack Query / Jotai |
| **Rust Stack** | Latest stable **Rust** (`edition = "2024"`), **Axum**, **SQLx** (`tls-rustls`), **Tokio**, **Utoipa** + **utoipa-axum** + **Scalar**, **Jiff** + **jiff-sqlx**, **Moka**, **Bon**, **thiserror** / **anyhow**, **tracing**, **secrecy**, **Testcontainers** | Enforces named modules (`foo.rs` + `foo/bar.rs`) via `clippy::mod_module_files = "deny"`, bans `mod.rs` / `chrono` / `openssl-sys` / `unwrap()` outside tests, includes `deny.toml`, distroless `Dockerfile`, and `.githooks/` (standalone mode) |
| **GCP Terraform (Opt-in)** | **Terraform** (`>= 1.17`) + `hashicorp/google` (`~> 8.0`) | Cloud Run v2, Artifact Registry, Secret Manager, least-privilege IAM, optional Cloud SQL Postgres, `disable_on_destroy = false` on APIs, `scripts/setup.sh`, two-phase `scripts/teardown.sh`, and offline `mock_provider` `tests/*.tftest.hcl` |
| **Agent Harness** | Composable `AGENTS.md` + stack-aware `.agents/hooks/` | `PostToolUse` tracks edited TS/Rust/Terraform files (<5ms); `Stop` batches formatting + runs only the active fast check (`moon run :verify-fast --affected`, `pnpm verify:fast`, or `cargo clippy` + unit tests) |

---

## Quick Start (Install into Antigravity)

```bash
git clone https://github.com/lednhatkhanh/mold.git ~/mold
ln -s ~/mold ~/.gemini/config/plugins/mold
```

---

## Skills

| Skill | Example Prompt | What It Does |
|---|---|---|
| **`mold-init`** | *"Initialize this project with mold"* | Asks Topology (`single` vs. Moon `monorepo`), Stack(s) (`nextjs`, `rust`, `nextjs,rust`), and Opt-ins (`--terraform`, `--drizzle`, `--auth`, `--query`), scaffolds deterministically, installs only non-overlapping project skills, and verifies. |
| **`mold-add-rust`** | *"Add a Rust backend with mold"* | Scaffolds a standalone Rust backend or adds `services/api` into a Moon monorepo with Axum, SQLx, Tokio, Utoipa + Scalar, Jiff, Moka, Bon, and Testcontainers Postgres. |
| **`mold-add-terraform`** | *"Add GCP Terraform with mold"* | Adds `infra/gcp/` (Cloud Run v2 + optional Cloud SQL) with `scripts/setup.sh`, two-phase `scripts/teardown.sh`, and offline `mock_provider` `.tftest.hcl` tests. |
| **`mold-add-drizzle`** | *"Add Drizzle ORM with mold"* | Next.js/TS Postgres ORM via pnpm 12 native skill + CLI (no MCP). |
| **`mold-add-auth`** | *"Add Better Auth with mold"* | Next.js/TS Better Auth + `authedAction` middleware (no MCP). |
| **`mold-audit`** | *"Audit this repository against mold standards"* | Auto-detects active stacks (`package.json`, `Cargo.toml`, `.moon/`, `infra/gcp/terraform.tf`, or legacy `turbo.json` → Moon migration playbook) and reports Critical/Recommended/Hygiene findings. |
| **`mold-refresh`** | *"Run mold-refresh"* | Checks Node LTS, npm packages, `@moonrepo/cli`, Rust stable + crates.io, Terraform + Google provider, docs, and global skill drift (24h quarantine enforced) before proposing updates. |

---

## CLI Commands (Zero Runtime Dependencies, Node 26+ Native TS)

```bash
pnpm typecheck          # Strict tsc --noEmit across Mold's scripts and hook templates
pnpm check:skills       # Scan global skills & flag duplicates/overlaps
pnpm check:upstream     # Check Node LTS, npm, Moon, Rust + crates.io, Terraform + Google provider, docs, skillRepos
pnpm refresh:baseline   # Re-seed portable baseline.json + gitignored .mold-local.json

# Deterministic scaffolding examples:
pnpm scaffold -- --target <dir> --topology single --stacks nextjs --install --skills
pnpm scaffold -- --target <dir> --topology single --stacks rust --terraform
pnpm scaffold -- --target <dir> --topology monorepo --stacks nextjs,rust --terraform --install --skills

pnpm audit -- --project <dir>   # Stack-auto-detecting Mold v2.0 auditor (<200ms)
pnpm test:smoke                 # End-to-end smoke test across all 3 matrices (Next.js, Rust+Terraform, Moon polyglot)
```

See [SPEC.md](./SPEC.md) for the full specification and [CHANGELOG.md](./CHANGELOG.md) for release notes and Turborepo → Moon migration steps.
