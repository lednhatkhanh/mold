---
name: mold-audit
description: >-
  Audits an existing repository (Next.js, Rust, Moon monorepo, or GCP Terraform)
  against Mold v2.0 standards, flags legacy Turborepo repos for Moon migration, and
  checks global-vs-project skill hygiene without silently modifying files. Use when
  reviewing, checking, or bringing an existing repo up to Mold standards.
---

# mold-audit

Audit an existing repository against **Mold v2.0** rules (see `SPEC.md` at the Mold plugin root) and produce a prioritized, read-only gap report before making any edits. The auditor auto-detects which stacks exist (`package.json`, `Cargo.toml`, `.moon/`, `infra/gcp/terraform.tf`, or legacy `turbo.json`) so unrelated checks never fire false positives.

## Steps

1. **Run the automated Mold auditor (<200ms):**
   ```bash
   node <mold-root>/scripts/audit-project.ts --project .
   ```
   This deterministically checks:
   - **Skill hygiene:** Global skill duplicates and project `.agents/skills/` overlaps.
   - **Monorepo (Moon vs. legacy Turborepo):** Flags `turbo.json` / `"turbo"` for Moon migration; verifies `.moon/workspace.yml`, `.moon/toolchains.yml`, local `.moon/cache/schemas/*.json` `$schema` paths, and `.moon/cache` in `.dockerignore`.
   - **Next.js / TypeScript** *(when `package.json` exists)*: `type: module`, `pnpm@12`, `#/*` imports, banned deps, exact-pinned `0.x`/`rc` specs, `minimumReleaseAge`, strict TS flags, `reactCompiler`/`cacheComponents` (plus banning `export const dynamic = "force-dynamic"` under `cacheComponents`), `.oxlintrc.json`, `oxfmt.config.ts`, `playwright.config.ts` production server, `server-only`, cross-feature deep imports, `as unknown as`, unjustified manual memoization, and generic `index.ts` barrels.
   - **Rust** *(when `Cargo.toml` exists)*: `edition = "2024"`, `clippy::mod_module_files = "deny"`, zero `mod.rs` files under `src/**`, `rust-toolchain.toml`, `deny.toml`, and banned `chrono` crate.
   - **GCP Terraform** *(when `terraform.tf` exists)*: `disable_on_destroy = false` on `google_project_service`, presence of both `scripts/setup.sh` and `scripts/teardown.sh`, `tests/*.tftest.hcl` unit tests, and zero committed `*.tfstate` or `terraform.tfvars`.

2. **Perform high-judgment architectural review** (only for stacks present in the repo):
   - **Next.js / TS:** DTO & authz boundaries, `useEffect` discipline, `<Suspense>` around request-time reads, typed cache tags, `Result<T, E>` + discriminated unions.
   - **Rust:** Defer to global `rust-best-practices` / `rust-review`; check `bon::Builder` usage on multi-arg types, `jiff` + `jiff-sqlx` usage, `utoipa-axum` route registration, `moka` cache TTLs, `SecretString` redaction, and real Postgres Testcontainers coverage.
   - **Terraform / GCP:** Defer to global `terraform-style-guide` / `terraform-test` / `gcloud`; verify two-phase teardown cleanly unlocks `deletion_protection` and leaves zero orphaned billable resources.

3. **Migrating legacy Turborepo → Moon** *(if `turbo.json` was detected)*:
   ```bash
   moon init
   moon extension add migrate-turborepo
   moon ext migrate-turborepo -- --cleanup
   ```
   Then clean up per Moon's migration caveats: add `inheritedBy` to `.moon/tasks/*.yml`, verify `env`-only tasks include `'**/*'`, remove `migrate-turborepo` from `.moon/extensions.yml`, replace `"turbo"` with `"@moonrepo/cli"`, and install `moonrepo/moon --skill debug-task`.

4. **Report findings** grouped into **Critical**, **Recommended**, and **Hygiene**, and **wait for approval** before applying fixes.
