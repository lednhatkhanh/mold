# Mold

**Stop re-explaining your stack — or typing scaffold flags — to Antigravity.**

Mold is an **Antigravity-only** polyglot plugin (v2.3) powered by a **100% native Rust CLI** (`bin/mold`, zero Node.js/npm required to run Mold itself) that deterministically scaffolds, promotes, upgrades, audits, and refreshes:
- **Standalone Next.js (App Router + TypeScript)** repos (zero Rust, zero Moon, zero Terraform; `es-toolkit` & `foxact` always core; agent-decided `nuqs`, Drizzle, Better Auth, TanStack Query; strict `no-unsafe-*` & Vitest AI rules)
- **Standalone Rust backend** repos (`axum`, `tokio`, `utoipa` + Scalar + zero-DB OpenAPI export, `jiff`, `bon`, Edition `2024`, named module layout via `clippy::mod_module_files` & `unsafe_code = "forbid"` — **100% Node-free including Antigravity hooks**, with agent-decided opt-in `sqlx` Postgres + `jiff-sqlx` + Testcontainers and `moka` cache)
- **Moon (`titon.dev/moon`) polyglot monorepos** combining Next.js, Rust, optional **OpenAPI → TS contracts** (`packages/contracts/`), optional **local dev Compose** (`compose.yaml`), and optional GCP Terraform (**Turborepo dropped completely**)
- **Isolated `mold-auditor` subagent** (`agents/mold-auditor.md`) and **opt-in `PreToolUse` safety guardrails** (`mold hook pre-tool`)

All with **zero global rule pollution** (progressive-disclosure Skills only), **zero duplicate skills** (scans `~/.gemini/config/` before installing any project skill with `-a antigravity`), and **zero manual build commands** (`bin/mold` auto-compiles silently on first use or after source edits, then executes in ~1ms).

---

## Quick Start (Install into Antigravity — Zero Build Commands Needed)

```bash
git clone https://github.com/lednhatkhanh/mold.git ~/mold
ln -s ~/mold ~/.gemini/config/plugins/mold
```

Then just talk to Antigravity in plain English — you never need to type CLI flags:
- *"Initialize this project with mold — build a stateless Rust webhook proxy on Cloud Run"*
- *"Initialize this project with mold — build a Next.js SaaS dashboard with login and Postgres"*
- *"Audit this repository against mold standards"*
- *"Refresh mold"*

---

## Modular Stack Matrix (v2.3)

| Layer | Core (Always Included) | Agent-Decided Opt-Ins (`mold add ...`) |
|---|---|---|
| **Monorepo** | Single-stack by default (zero Moon overhead) | **Moon** (`titon.dev/moon`) + `.prototools` when 2+ apps/services exist |
| **Next.js / TS** | Latest Node LTS, **pnpm 12+**, **Next.js 16.5** (`cacheComponents`, `reactCompiler`), **Oxlint** + **`@shadcn/lint`**, **Oxfmt**, **React Aria**, **Tailwind v4**, `cn`, **`es-toolkit`**, **`foxact`**, **TanStack Form**, **Zod 4**, **`next-safe-action`**, **Temporal**, **Vitest**, **Playwright**, **`knip`**, **Lefthook** | **`nuqs`** *(recommended — default ON for interactive apps, OFF for static sites)*, **Drizzle ORM** (`drizzle`), **Better Auth** (`auth`), **TanStack Query v5** (`query`), **Jotai** (manual opt-in only) |
| **Rust** | Latest stable **Rust** (`edition = "2024"`), **Axum**, **Tokio**, **tower-http**, **Utoipa** + **utoipa-axum** + **Scalar**, **Jiff**, **Bon**, **thiserror** / **anyhow**, **tracing**, **secrecy**, **uuid** v7, `clippy::mod_module_files = "deny"`, `deny.toml`, distroless `Dockerfile`, `.githooks/` (standalone) — **boots with zero `DATABASE_URL`** | **`rust-db`** (`sqlx` `tls-rustls` Postgres + `jiff-sqlx` + `migrations/` + `testcontainers-modules`), **`rust-cache`** (`moka::future::Cache`) |
| **GCP Terraform** | Opt-in `infra/gcp/` (Cloud Run v2, Artifact Registry, least-privilege IAM, `disable_on_destroy = false`, `scripts/{setup,teardown}.sh`, offline `mock_provider` `tests/*.tftest.hcl`) | Conditional `database_url` Secret Manager secret & Cloud SQL Postgres (auto-synced to DB usage) |
| **Antigravity Harness** | Composable `AGENTS.md` (enforced `< 24,000` bytes) + native Rust `.agents/hooks.json` (`bin/mold hook`, <2ms, zero Node dep) | Progressive `mold add <capability>` mid-project promotion |

---

## Skills

| Skill | What It Does |
|---|---|
| **`mold-init`** | Infers topology, stacks, and opt-ins from your description (or asks via 1-click Antigravity `ask_question` when vague), runs `bin/mold init`, installs only non-overlapping `-a antigravity` skills, and verifies. |
| **`mold-add-rust`** | Scaffolds a 100% Node-free standalone Rust service or adds `services/api` into a Moon monorepo, and promotes `rust-db` / `rust-cache` on demand. |
| **`mold-add-terraform`** | Adds `infra/gcp/` (Cloud Run v2 + conditional DB secret / Cloud SQL) with `scripts/setup.sh`, two-phase `scripts/teardown.sh`, and offline `mock_provider` `.tftest.hcl` tests. |
| **`mold-add-drizzle`** | Next.js/TS Postgres ORM via `bin/mold add drizzle` + pnpm 12 native skill + CLI (no MCP). |
| **`mold-add-auth`** | Next.js/TS Better Auth via `bin/mold add auth` + `-a antigravity` skills (no MCP). |
| **`mold-audit`** | Runs `bin/mold audit` (<20ms) across auto-detected stacks (`package.json`, `Cargo.toml`, `.moon/`, `infra/gcp/terraform.tf`, or legacy `turbo.json` → Moon migration) and Antigravity hygiene. |
| **`mold-refresh`** | Runs `bin/mold check-upstream` (24h supply-chain quarantine enforced via `jiff`) and proposes updates before touching `baseline.json`. |

---

## Under the Hood (`bin/mold` Rust CLI)

Antigravity runs these for you automatically; you can also invoke them directly if desired:

```bash
./bin/mold check-skills                   # Scan Antigravity ~/.gemini/config/ skills & flag duplicates
./bin/mold check-upstream                 # Check Node LTS, npm, Moon, Rust + crates.io, Terraform, docs, skillRepos
./bin/mold check-upstream --write-baseline
./bin/mold audit --project <dir>          # Auto-detecting Mold v2.3 auditor (<20ms)
./bin/mold upgrade --target <dir>         # Non-destructively sync hooks, Moon tasks & toolchains
./bin/mold add <capability> --target <dir> # Promote nuqs, drizzle, auth, query, rust-db, rust-cache, contracts, compose, terraform, safety-hooks
./bin/mold smoke-test                     # End-to-end verification across all 4 matrices
```

See [SPEC.md](./SPEC.md) for the full specification, [ROADMAP.md](./ROADMAP.md) for Go support & planned capabilities, and [CHANGELOG.md](./CHANGELOG.md) for release notes.
