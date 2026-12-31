---
name: mold-audit
description: >-
  Audits an existing repository (Next.js, Rust, Moon monorepo, OpenAPI contracts, Compose, or GCP Terraform)
  against Mold v3.1 standards, flags legacy Turborepo repos for Moon migration,
  checks Antigravity-only harness hygiene (24,000-byte AGENTS.md cap, stray agent
  files), and checks global-vs-project skill hygiene without silently modifying
  files. Use when auditing, reviewing, upgrading, or checking an existing repository's stack, hooks, skills, or Antigravity harness (even if Mold is not mentioned).
---

# mold-audit

Audit an existing repository against **Mold v3.1** rules (see `SPEC.md` at the Mold plugin root) and produce a prioritized, read-only gap report before making any edits. The native Rust auditor auto-detects which stacks exist (`package.json`, `Cargo.toml`, `.moon/`, `compose.yaml`, `infra/gcp/terraform.tf`, or legacy `turbo.json`) so unrelated checks never fire false positives.

> **Isolated review option:** For large repos or deep architectural audits, delegate to the read-only **`mold-auditor`** subagent (`agents/mold-auditor.md`) so the full file inspection runs in a separate context window without bloating the main chat.

## Steps

1. **Run the automated Mold auditor (<20ms):**
   ```bash
   <mold-root>/bin/mold audit --project .
   ```
   This deterministically checks:
   - **Antigravity skill & harness hygiene:** Global skill duplicates (`~/.gemini/config/`), project `.agents/skills/` overlaps, legacy Turborepo skills (`turborepo` / legacy `add`), unscoped `toss/es-toolkit` maintainer skills (`compat-review`, `issue-label`, `issue-review`, `pr-review`, `pr-triage`, `release`), stale `turborepo` / maintainer / orphaned entries in `skills-lock.json`, missing Moon `debug-task` skill, `AGENTS.md` exact `24,000`-byte cap, `.agents/hooks.json` (flagging legacy `node ./hooks/*.ts` commands or leftover `.agents/hooks/*.ts` scripts), and stray non-Antigravity agent files (`CLAUDE.md`, `.claude/`, `.cursor/`, `.codex/`).
   - **Monorepo (Moon vs. legacy Turborepo):** Flags `turbo.json` / `"turbo"` for Moon migration and stale `.turbo` / `TURBO_` references in `.gitignore`, `.dockerignore`, `.oxlintrc.json`, `oxfmt.config.ts`, and `knip.json`; verifies `.moon/workspace.yml`, `.moon/toolchains.yml`, local `.moon/cache/schemas/*.json` `$schema` paths, `.moon/cache` in `.dockerignore`, and `packages/contracts/moon.yml` excluding `test`/`test-changed` (`mergeDeps: "replace"`) when `vitest` is absent.
   - **Next.js / TypeScript** *(when `package.json` exists)*: `type: module`, `pnpm@12`, `#/*` imports, exact-pinned `0.x`/`rc` specs, `minimumReleaseAge`, strict TS flags, `reactCompiler`/`cacheComponents` (plus flagging `export const dynamic = "force-dynamic"` incompatibility under `cacheComponents`), `.oxlintrc.json` (including `typescript/no-explicit-any` + 5 `typescript/no-unsafe-*` rules and `**/public/**/*.{js,mjs,cjs}` handling for PWA workers), `oxfmt.config.ts`, `vitest.config.ts` (`restoreMocks: true`), `playwright.config.ts` production server, web Dockerfiles copying `packages/contracts` alongside `apps/web`, `server-only`, cross-feature deep imports, unjustified manual memoization, and generic `index.ts` barrels.
   - **Rust** *(when `Cargo.toml` exists — single crate or multi-crate `crates/*` / `services/*` workspace)*: `edition = "2024"` (including `edition.workspace = true`), workspace member `[lints]` inheritance, `unsafe_code = "forbid"` (or `"deny"` when justified for FFI with `// SAFETY:` comments), companion `unsafe_op_in_unsafe_fn` / `undocumented_unsafe_blocks` / `multiple_unsafe_ops_per_block` guardrails, `clippy::mod_module_files = "deny"`, `rust-toolchain.toml`, and `deny.toml`.
   - **Docker Compose** *(when `compose.yaml` or legacy `docker-compose.y*ml` exists)*: canonical `compose.yaml` filename, pinned image tags (no `:latest`), and `healthcheck:` on DB/cache services.
   - **GCP Terraform** *(auto-detected in `infra/gcp/`, `infra/*`, `terraform/`, or `./terraform.tf`)*: `disable_on_destroy = false` on `google_project_service`, presence of both `scripts/setup.sh` and `scripts/teardown.sh`, `tests/*.tftest.hcl` unit tests, and zero git-tracked or unignored `*.tfstate` / `terraform.tfvars` files.

2. **Perform high-judgment architectural review** (only for stacks present in the repo):
   - **Next.js / TS:** DTO & authz boundaries, `useEffect` discipline, `<Suspense>` around request-time reads, typed cache tags, `Result<T, E>` + discriminated unions.
   - **Rust:** Defer to global `rust-best-practices` / `rust-review`; check `bon::Builder` usage on multi-arg types, `jiff` usage, `utoipa-axum` route registration, `SecretString` redaction, and (when DB/cache enabled) `moka` cache TTLs + Testcontainers Postgres coverage.
   - **Terraform / GCP:** Defer to global `terraform-style-guide` / `terraform-test` / `gcloud`; verify two-phase teardown cleanly unlocks `deletion_protection` and leaves zero orphaned billable resources.

3. **Migrating legacy Turborepo → Moon** *(if `turbo.json` was detected)*:
   Install `@moonrepo/cli` locally first (or install `moon` globally via `proto install moon`) so migration works without a global `moon` binary:
   ```bash
   pnpm add -D -w @moonrepo/cli
   pnpm exec moon init
   pnpm exec moon extension add migrate-turborepo
   pnpm exec moon ext migrate-turborepo -- --cleanup
   ```
   Then remove `migrate-turborepo` from `.moon/extensions.yml`, remove `"turbo"` and stale `.turbo` config references, sync Mold's harness/tasks non-destructively via `<mold-root>/bin/mold upgrade --dry-run` → `<mold-root>/bin/mold upgrade --cleanup-legacy`, and install `pnpm dlx skills add titon/moon --skill debug-task -a antigravity -p -y`.

4. **Non-destructive harness upgrades (`mold upgrade` / `mold sync-harness`):**
   To update `.agents/hooks.json`, `.prototools`, `.moon/toolchains.yml`, and `.moon/tasks/*.yml` (plus optional `--catalog` bumps without downgrading higher pinned floors, and `--cleanup-legacy` removal of old `.agents/hooks/*.ts`, unscoped `es-toolkit` maintainer skills, and stale `skills-lock.json` entries) without touching app code or `AGENTS.md`:
   ```bash
   <mold-root>/bin/mold upgrade --target . --dry-run
   <mold-root>/bin/mold upgrade --target . --cleanup-legacy
   ```

5. **Report findings** grouped into **Critical**, **Recommended**, and **Hygiene**, and **wait for approval** before applying fixes.
