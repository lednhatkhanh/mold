# Changelog

All notable changes to **Mold** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [3.1.1] — 2026-12-31

### Fixed
- **Zero-skill natural-language auto-activation across Mold skills & `AGENTS.md`:**
  - Broadened `SKILL.md` frontmatter trigger descriptions across `mold-init`, `mold-audit`, `mold-add-rust`, `mold-add-drizzle`, `mold-add-auth`, and `mold-add-terraform` so Antigravity activates them automatically on natural project/feature requests even when the user does not explicitly mention "Mold" or invoke a skill name.
  - Updated `compose_agents_md` in `src/commands/scaffold/templates.rs` to instruct agents to apply matching Mold skills (`mold-add-*`, `mold-audit`) automatically without waiting for the user to name a skill.
- **Preserved already-enabled `pre-tool-safety-guard` and validated JSON during `mold init`:**
  - `scaffold_project` now preserves an existing enabled `pre-tool-safety-guard` (alongside custom hooks such as Loom's `loom-git-guard`) when re-running `mold init` without `--safety-hooks`, and refuses to silently overwrite malformed `.agents/hooks.json`.
- **Case-resilient Antigravity hook payloads (`mold hook`):**
  - Added lowercase `path` and `command` serde aliases alongside `Path` and `CommandLine` in `ToolCallArgs` (`src/commands/hook.rs`) so `post-edit`, `on-stop`, and `pre-tool` hooks stay resilient across payload casing variants.

---

## [3.1.0] — 2026-12-31

### Changed
- **Upstream toolchain, package & crate baseline refresh:**
  - Updated `baseline.json` and offline fallback defaults to the latest mature releases (`> 24h` supply-chain quarantine): `pnpm` `12.31.0`, `oxlint` `1.100.0`, `oxfmt` `0.85.0` (exact-pinned), `orval` `8.57.0`, `knip` `6.59.0`, `@tanstack/react-query` `5.109.0`, `thiserror` `2.0.27`, and `tokio` `1.55.1`.
  - Refreshed tracked skill repository commits (`toss/es-toolkit` `51282f4930b9`, `titon/moon` `2c6f48ed6c09`, `next-safe-action/skills` `6cb3f01c866f`) and official documentation hashes (`moon-debug-task`, `moon-mcp`, `moon-migrate-turborepo`, `next-safe-action-llms`, `next-safe-action-skills`).
- **Migrated Moon `debug-task` skill source from `moonrepo/moon` to `titon/moon`:**
  - Aligned `sources.json`, `SPEC.md`, `skills/mold-audit/SKILL.md`, `src/commands/scaffold.rs`, and `src/commands/audit/harness.rs` with Moon's relocated GitHub repository (`titon/moon`) and updated official `debug-task` documentation.
- **Mold CLI Cargo dependency lockfile refresh (`Cargo.lock`):**
  - Updated 18 Rust dependencies to the latest Rust `1.101`-compatible versions (`reqwest` `0.13.6`, `serde_json` `1.0.158`, `tokio` `1.55.1`, `thiserror` `2.0.28`, `tower-http` `0.7.1`, `syn` `3.0.14`, `proc-macro2` `1.0.113`, `bitflags` `2.13.4`, `hyper-util` `0.1.23`, and transitive crates).
- **Mold v3.1 release baseline:** Advanced plugin manifest, Cargo crate, templates, skills, `mold-auditor`, docs, and `mold-upstream-checker/3.1` user agent from `3.0.0` (`v3.0`) to **`3.1.0`** (`v3.1`).

---

## [3.0.0] — 2026-12-31

### Added
- **First-class Loom coexistence in `mold hook pre-tool` & `mold add safety-hooks`:**
  - `mold hook pre-tool` now resolves `toolCall.args.Cwd` / `payload["cwd"]` (and tracks `cd` / `git -C` across chained segments), walking ancestors up to `.git` to detect `.agents/workflow.json`. When Loom is opted in, Mold automatically defers `git push --force` and `git reset --hard` checks to Loom's `loom-git-guard` while keeping Terraform, Drizzle, SQLx, and Docker volume destruction guards active (standalone Mold repos without Loom retain full git protection).
  - Extracted shared `merge_managed_hooks` into `src/commands/scaffold/templates.rs` and reused it across `mold init`, `mold upgrade`, and `mold add safety-hooks` so adding or upgrading safety hooks non-destructively preserves `"loom-git-guard"` and all custom hook entries (refusing to overwrite malformed `.agents/hooks.json`).
  - Documented Loom hook coexistence and deferral behavior in `skills/mold-init/SKILL.md`.
  - Added unit tests covering non-destructive Loom hook preservation (`add_safety_hooks_preserves_loom_git_guard_and_custom_hooks`) and Loom git deferral (`pre_tool_defers_git_to_loom_when_workflow_json_exists_but_keeps_infra_db_docker_guards`).

### Changed
- **Mold v3.0 release baseline:** Advanced plugin, CLI, templates, skills, auditor, and `mold-upstream-checker/3.0` user agent from `2.3.3` (`v2.3`) to **`3.0.0`** (`v3.0`).

---

## [2.3.3] — 2026-12-25

### Changed
- **Upstream toolchain & package baseline refresh:**
  - Advanced Rust stable baseline, `rust-toolchain.toml`, and Mold MSRV from `1.100.1` (`1.100`) to **`1.101.0`** (`1.101`, Edition 2024).
  - Updated `baseline.json` and offline fallback defaults to the latest mature releases: `better-auth` `1.7.32` (exact-pinned), `knip` `6.58.0`, `next-safe-action` `8.7.5`, `@axe-core/playwright` `4.14.1` fallback, `moonrepo/moon` skill repo commit `4387e5cedd86`, and `pnpm-agent-skills` doc hash.
- **Mold CLI crate upgrades (`Cargo.toml` / `Cargo.lock`):**
  - Upgraded `reqwest` (`0.12` → `0.13`, `rustls-tls` → `rustls`), `sha2` (`0.10` → `0.11`), and `toml` (`0.8` → `1`, migrating Cargo manifest parsing from `toml::Value::from_str` to `toml::from_str::<toml::Table>`), and aligned the `mold-upstream-checker/2.3` user agent.

---

## [2.3.2] — 2026-12-24

### Fixed
- **`packages/contracts/moon.yml` & Terraform mutex breaking workspace-wide `moon run :verify-fast`:**
  - Emitted `workspace.inheritedTasks.exclude: ["test", "test-changed"]`, a `lint` dependency on `~:generate`, and a `verify-fast` override with `options.mergeDeps: "replace"` (`format-check`, `typecheck`, `lint`) in `packages/contracts/moon.yml` so packages without `vitest` no longer fail `contracts:test-changed` with `vitest: command not found`.
  - Added `options.mutex: "terraform"` to `validate` and `test` in `.moon/tasks/tag-terraform.yml` so parallel `gcp:validate` and `gcp:test` runs under `moon run :verify-fast` never race on `.terraform/providers/`.
  - Added a `mold audit` check flagging `packages/contracts/moon.yml` files that inherit `test-changed` without `vitest` installed.
- **Multi-crate Rust workspace support in `mold add contracts` (auto-detect + `--api-path`):**
  - Replaced the hardcoded `services/api` check with `resolve_rust_api_target`, which auto-detects `services/api`, a `backend`-tagged Rust crate in `crates/*` / `services/*` / Cargo workspace members (e.g. `crates/tracker-api`), or an unambiguous `utoipa`/`src/openapi.rs` crate — and added `--api-path <path>` on `mold add` to select any crate explicitly.
  - Parameterized `packages/contracts/orval.config.ts`, `packages/contracts/moon.yml` (`<moon_id>:export-openapi` + `/<api_rel>/openapi.json`), `export_openapi.rs` backfilling, and `moon.yml` `tasks:` insertion (including crates whose `moon.yml` has no `tasks:` block yet).
- **Plain-JS browser workers (`public/sw.js`) under `oxlint --type-aware`:**
  - Added a `**/public/**/*.{js,mjs,cjs}` override in `.oxlintrc.json.tmpl` disabling the 5 `typescript/no-unsafe-*` rules (while keeping security and correctness checks active) so PWA service workers outside `tsconfig.json`'s DOM lib no longer produce false-positive `no-unsafe-*` errors.
  - Added a `mold audit` hygiene check when plain-JS files exist under `public/` without `public` handling in `.oxlintrc.json`.
- **Containerized web builds (`Dockerfile.web` / `apps/web/Dockerfile`) with `packages/contracts`:**
  - Updated `mold add contracts` to automatically insert `COPY packages/contracts/package.json ./packages/contracts/package.json` and `COPY packages/contracts ./packages/contracts` into existing web Dockerfiles (`Dockerfile.web`, `apps/web/Dockerfile`, `docker/Dockerfile.web`, or root `Dockerfile` referencing `apps/web`) when selective `apps/web` copies are used, so `pnpm install --frozen-lockfile` and `next build` stay green in Docker.
  - Added a matching `mold audit` check catching web Dockerfiles that copy `apps/web/package.json` or `apps/web` without `packages/contracts`.
- **Complete Rust v2.2 → v2.3 unsafe-lint drift detection in `mold audit`:**
  - Updated `audit_rust` to check `unsafe_op_in_unsafe_fn`, `undocumented_unsafe_blocks`, and `multiple_unsafe_ops_per_block` (both string and `{ level = ... }` table syntax) even when `unsafe_code = "forbid"` is already set (reporting missing defense-in-depth lints as `Hygiene`, and as `Recommended` when `unsafe_code` is relaxed to `"deny"`).

### Verification
- Strengthened `mold smoke-test` Matrix `[4/4]` to run workspace-wide `moon run :verify-fast` (covering `web`, `contracts`, `api`, and `gcp` together), assert `contracts:verify-fast` excludes `test-changed`, and lint a real plain-JS `apps/web/public/sw.js` service worker under `oxlint --type-aware`.

---

## [2.3.1] — 2026-12-24

### Changed
- **Replaced maintenance-mode `openapi-typescript` + `openapi-fetch` with Orval (`^8.55.0`, native Fetch client):**
  - Eliminated the `typescript: "^5.9.3"` workaround inside `packages/contracts/` so 100% of every workspace uses the default official **TypeScript 7 (TypeScript Go)** compiler (`typescript: "catalog:"`), with zero runtime dependencies in `packages/contracts/` and explicit `.ts` imports (`import { apiFetch } from './fetcher.ts'`).
  - Added `orval`, `orval-llms` (`https://orval.dev/llms.txt`), and `orval-fetch` to `sources.json`, refreshed `baseline.json` to the latest mature upstream versions (`thiserror` `2.0.24`, `uuid` `1.30.0`, `orval` `8.55.0`, plus updated skill repo SHAs and doc hashes while respecting the 24h quarantine window), and flagged maintenance-mode `openapi-typescript`/`openapi-fetch` in `mold audit`.
  - Added `esbuild: true` to `pnpm-workspace.yaml` `allowBuilds` only when `contracts` is active.

### Fixed
- **Moon `typescript.yml` `lint` race with `contracts:generate`:** Added `deps: ["^:build"]` to `lint` in `.moon/tasks/typescript.yml` so `api:export-openapi` → `contracts:generate` always completes before type-aware `oxlint` runs in downstream packages.
- **Post-codegen `oxfmt --check` failure on generated contracts:** Added `**/packages/contracts/src/generated.ts` to `ignorePatterns` in both `.oxlintrc.json.tmpl` and `oxfmt.config.ts.tmpl` (and auto-patched both in `mold add contracts`).
- **Monorepo Rust `services/api/Dockerfile` & Cargo workspace MSRV warning:**
  - Updated `build_rust_dockerfile` to pass `--bin <crate_name>` (skipping `export_openapi` in production container builds) and made monorepo `services/api/Dockerfile` workspace-aware (`COPY Cargo.toml Cargo.lock* ./` + `COPY services/api ./services/api` + `-p <crate_name> --bin <crate_name>`).
  - Emitted `[workspace.package]` (`edition` + `rust-version`) in root `Cargo.toml` and inherited `edition.workspace = true` / `rust-version.workspace = true` in `services/api/Cargo.toml`, eliminating `warning: unused field rust-version in workspace.package` under Moon's `addMsrvConstraint: true`.
- **`PreToolUse` (`mold hook pre-tool`) parser hardening:** Added recursive `sh -c`/`bash -c`/`zsh -c` unwrapping, quote-aware segment splitting & multi-word literal masking (eliminating false positives on `git commit -m "a && terraform destroy"`), env-prefix / `sudo` / `env` / `command` wrapper stripping, combined short-flag cluster detection (`-uf`, `-vf`, `--force-if-includes`), and unquoted `teardown.sh` path matching.
- **`mold add` mid-project promotion edge cases:**
  - `mold add contracts` now backfills `services/api/src/bin/export_openapi.rs`, upgrades unmodified pre-v2.3 `services/api/src/openapi.rs` to expose `openapi_spec()`, ensures `"packages/*"` and `allowBuilds.esbuild: true` in `pnpm-workspace.yaml`, and patches `.oxlintrc.json` + `oxfmt.config.ts`.
  - `mold add compose --redis` now non-destructively splices Valkey `cache:` + `valkeydata:` into an existing Postgres-only `compose.yaml` and appends `REDIS_PORT`/`REDIS_URL` to `.env.example` without clobbering custom user vars.
- **`mold upgrade` preserves custom user hooks in `.agents/hooks.json`:** Merges Mold's 3 managed hook entries into existing `.agents/hooks.json` while keeping any custom team hooks intact.
- **`mold audit` accuracy improvements:**
  - Added JSONC comment + trailing-comma support in `read_json` (`tsconfig.json` and `.oxlintrc.json` with comments no longer false-positive or skip checks).
  - Verified every Cargo workspace member inherits `[lints] workspace = true` or declares `[lints.rust]` / `[lints.clippy]`, and matched `// SAFETY:` case-insensitively to align with Clippy.
  - Fixed Compose image tag validation to ignore registry ports (`localhost:5000/postgres`) and inspect `${VAR:-default}` fallbacks (`${TAG:-latest}`).

### Hygiene & Verification
- Swept all remaining stale `v2.2` strings to `v2.3`, added a concise `compose.yaml` section in composed `AGENTS.md`, added `yml,yaml` to `lefthook.yml.tmpl` pre-commit format globs, and removed 4 dead legacy templates (`Dockerfile.tmpl`, `knip.json.tmpl`, `pnpm-workspace.yaml.tmpl`, `src-starters/app-layout.tsx`).
- Strengthened `mold smoke-test` Matrix `[4/4]` to import and call Orval-generated `liveness({ baseUrl })` inside `apps/web/src/lib/api.ts` through `moon run web:verify-fast`, `moon run web:build`, post-codegen `pnpm exec oxfmt --check`, and zero-warning `moon run api:build`.

---

## [2.3.0] — 2026-12-24

### Added
- **Tight TypeScript `any` & Rust `unsafe` lints and audits (zero bloat):**
  - Added the 5 type-aware `typescript/no-unsafe-*` Oxlint rules (`argument`, `assignment`, `call`, `member-access`, `return`) alongside `typescript/no-explicit-any` in `.oxlintrc.json.tmpl`, plus a single consolidated `mold audit` check verifying they remain enabled.
  - Added `clippy::undocumented_unsafe_blocks = "deny"` and `clippy::multiple_unsafe_ops_per_block = "deny"` to Mold's own `Cargo.toml` and generated Rust `Cargo.toml` lints (alongside `unsafe_code = "forbid"` and `unsafe_op_in_unsafe_fn = "deny"`).
  - Updated `mold audit` Rust checks to verify `unsafe_code = "forbid"` (or `"deny"` when justified for FFI, paired with `undocumented_unsafe_blocks = "deny"` and `// SAFETY:` comments on every `unsafe {` block).
- **Vitest AI testing source, `restoreMocks: true`, & curated Oxlint `vitest` rules:**
  - Tracked `https://vitest.dev/guide/learn/writing-tests-with-ai.md` in `sources.json` and `baseline.json`.
  - Enabled `restoreMocks: true` in `vitest.config.ts.tmpl` with a corresponding Hygiene check in `mold audit`.
  - Added 7 high-signal non-correctness Oxlint `vitest` rules in the `**/*.test.{ts,tsx}` override (`no-commented-out-tests`, `no-identical-title`, `no-import-node-test`, `consistent-vitest-vi`, `prefer-import-in-mock`, `prefer-spy-on`, `no-duplicate-hooks`), omitting noisy style rules.
  - Documented concise Vitest AI testing conventions in `AGENTS.md.tmpl`, `references/agent-harness.md`, and `references/toolchain.md`.
- **Milestone 2 — Build-Time OpenAPI → TypeScript Contracts (`packages/contracts/`):**
  - Extracted pure `openapi_router()` / `openapi_spec()` helpers in Rust `src/openapi.rs` (zero DB/state required) and generated `src/bin/export_openapi.rs` to write `openapi.json` at build/test time.
  - Added `src/commands/scaffold/contracts.rs`, `--contracts` on `mold init`, and `mold add contracts` for Moon `nextjs,rust` monorepos — generating `packages/contracts/` (`openapi-typescript` + exact-pinned `openapi-fetch` `createApiClient`), `api:export-openapi` in `services/api/moon.yml`, `apps/web` `workspace:*` dep, `knip.json` workspace entry, and `.oxlintrc.json` ignore pattern for `schema.d.ts`.
  - Tracked `openapi-typescript` and `openapi-fetch` in `sources.json` and `baseline.json`.
- **Milestone 2 — Opt-In Local Dev Compose (`compose.yaml`):**
  - Added `src/commands/scaffold/compose.rs`, `--compose` / `--redis` on `mold init`, and `mold add compose [--redis]` — generating canonical `compose.yaml` (pinned `postgres:17-alpine`, optional `valkey/valkey:8-alpine`, native healthchecks, named volumes) and matching `.env.example`.
  - Added Compose hygiene checks in `mold audit` (flags legacy `docker-compose.y*ml`, `:latest`/untagged images, and missing `healthcheck:` on DB/cache services) and surfaced global `docker-compose-patterns` / `docker-destructive-guardrails` skill reuse.
- **Milestone 3 — Isolated `mold-auditor` Subagent (`agents/mold-auditor.md`):**
  - Added a read-only Antigravity plugin subagent that runs `bin/mold audit --project . --json` and performs focused high-judgment reviews across active stacks in a separate context window.
- **Milestone 3 — Opt-In `PreToolUse` Safety Guardrails (`mold hook pre-tool`):**
  - Added `HookEvent::PreTool` to the native Rust hook CLI returning strict protojson `{"decision":"ask","reason":"..."}` before destructive commands (`terraform`/`tofu destroy`, `teardown.sh`, `drizzle-kit drop`, `drizzle-kit push --force`, `sqlx migrate revert`/`database drop`/`database reset`, `git push --force`/`-f`/`--force-with-lease`, `git reset --hard`, `docker compose down -v`/`--volumes`, `docker volume rm`/`prune`).
  - Added `"pre-tool-safety-guard"` (`"enabled": false` by default) to `.agents/hooks.json.tmpl`, opt-in activation via `--safety-hooks` on `mold init` / `mold upgrade` or `mold add safety-hooks`, and preservation of already-enabled guards during `mold upgrade`.

---

## [2.2.2] — 2026-12-24

### Fixed
- **Space-safe `bin/mold` launcher freshness check:** Replaced unquoted `$([ -f ... ] && printf ...)` subshells in `bin/mold` with subshell-local `set -- "$@"` positional arguments so paths containing spaces never word-split while outer CLI `"$@"` arguments stay intact.
- **No semver floor downgrades in `mold upgrade --catalog`:** Preserves `@types/node` specs that already satisfy `>={node_major}.0.0` (e.g. keeping `^26.6.12` instead of rewriting to `^26.0.0`, while still advancing older majors like `^22.x` → `^26.0.0`) and preserves any catalog entry whose semver range is already higher than `baseline.json` under the same pinning policy.
- **Deleted-file turns in `mold hook on-stop`:** Stopped dropping deleted paths before gate planning so turns that only delete or rename tracked files still execute stack verification gates (`moon run :verify-fast --affected`, `pnpm verify:fast`, `cargo clippy` + tests, and `terraform` checks via ancestor-aware path canonicalization), while per-file `oxlint --fix` and `oxfmt` run only on existing files resolved against workspace `cwd`.
- **Unscoped `toss/es-toolkit` maintainer skills & stale `skills-lock.json` detection/cleanup:**
  - `mold audit` now flags the 6 internal `toss/es-toolkit` maintainer skills (`compat-review`, `issue-label`, `issue-review`, `pr-review`, `pr-triage`, `release` — verified via `skills-lock.json` source or `es-toolkit` `SKILL.md` markers so custom user skills never false-positive) as well as stale `turborepo`, maintainer, and orphaned entries in `skills-lock.json`.
  - `mold upgrade --cleanup-legacy` now removes verified `es-toolkit` maintainer skill folders and legacy `.agents/skills/turborepo`, and prunes stale/orphaned entries from `skills-lock.json`.
  - Synced `sources.json` and `SPEC.md` `toss/es-toolkit` install commands to `--skill guide --skill migrate --skill recommend`.
- **`deny.toml` `rustls` / `webpki-roots` 1.x compatibility:** Added `"CDLA-Permissive-2.0"` and `[licenses.private] ignore = true` to root `deny.toml` and `skills/mold-add-rust/resources/templates/deny.toml` so `cargo deny check` passes out of the box with `reqwest`/`sqlx` (`rustls`) and `publish = false` binaries.

---

## [2.2.1] — 2026-12-24

### Changed
- **Removed opinionated hard bans across `mold audit`, `deny.toml`, `AGENTS.md`, and skills:**
  - Dropped `BANNED_DEPENDENCIES`, `BANNED_PREFIXES`, the `chrono` crate ban, the `Critical` `mod.rs` file ban, and the `as unknown as` regex ban from `mold audit` so chosen stack defaults are stated positively without breaking third-party integrations or brownfield repos.
  - Cleared `[bans] deny = []` in root `deny.toml` and `skills/mold-add-rust/resources/templates/deny.toml` (retaining advisories, licenses, unknown-registry/git, wildcards, and `multiple-versions = "warn"`).
  - Kept true security, runtime-compatibility, and architectural boundary checks (`import "server-only"`, cross-feature deep imports, `force-dynamic` under `cacheComponents: true`, `AGENTS.md` 24KB cap, `0.x`/prerelease exact-pinning, and Terraform `disable_on_destroy = false` / `.tfstate` / `.tfvars` leak checks).
- **Modularized monolithic CLI command files into Rust 2024 named submodules (zero `mod.rs`):**
  - Split `src/commands/audit.rs` into `audit/{harness,nextjs,rust,terraform}.rs`.
  - Split `src/commands/scaffold.rs` into `scaffold/{templates,moon,nextjs,rust,terraform}.rs` with typed `TemplateWriter`, `WriteMode`, `FileMode`, and `RustScaffoldSpec`.
  - Split `src/commands/check_upstream.rs` into `check_upstream/{types,fetchers,docs,diff}.rs`.

### Fixed
- **Parallel `PostToolUse` dirty-marker race in `mold hook post-edit`:** Switched from unlocked JSON read-modify-write to atomic POSIX `O_APPEND` `.jsonl` writes and atomic rename-before-read consumption in `on-stop` (draining legacy `.json` markers cleanly).
- **Multi-stack verification gate skipping in `mold hook on-stop`:** Replaced the single `if / else if` gate chain with `plan_verification_gates` so touched JS/TS, Rust, and every affected Terraform root run independently (and Terraform-only edits in a Next.js repo no longer skip Terraform).
- **`bin/mold` launcher rebuild freshness check:** Added `Cargo.lock` and `rust-toolchain.toml` alongside `Cargo.toml` and `src/` so lockfile or toolchain updates trigger an automatic release rebuild.
- **`mold check-skills` path construction:** Removed redundant `dir.join(&dir)` + `last_mut()` overwrite in project skill discovery and added injectable `scan_skills_in` / `resolve_mold_root_from` helpers.

### Added
- **Expanded offline unit test suite (2 → 16 tests):** Added fast, zero-network unit tests covering `paths`, `hook` (including a 16-thread concurrent `post-edit` stress test and multi-stack gate planning), `check_skills`, `add` (Next.js idempotent promotion & Rust DB/cache/Terraform promotion), `audit`, `scaffold/templates`, and `check_upstream/{fetchers,docs,diff}` under Rust 2024 `unsafe_code = "forbid"`.

---

## [2.2.0] — 2026-12-24

### Added
- **Non-destructive harness upgrader (`mold upgrade` / alias `mold sync-harness`):**
  - Auto-detects repository topology (`single` vs. Moon `monorepo`), active stacks (`nextjs`, `rust`, `terraform`), and custom paths without ever touching application source code or `AGENTS.md`.
  - Syncs `.agents/hooks.json`, `.prototools`, `.moon/toolchains.yml`, and active `.moon/tasks/*.yml` templates cleanly, with `--dry-run` preview, `--cleanup-legacy` removal of v1.x `.agents/hooks/*.{ts,js,mjs,cjs}` files, and opt-in `--catalog` version bumps in `pnpm-workspace.yaml`.
- **Workspace-once `cargo deny check` in Moon (`.moon/tasks/tag-backend.yml`):**
  - Wires `cargo deny check` (`runFromWorkspaceRoot: true`, `mutex: "cargo-deny"`, manifest/lockfile-scoped `inputs`) into `backend` `:verify-fast` so `deny.toml` is enforced once per workspace rather than duplicated across `shared-rust` library crates.

### Fixed
- **Monorepo `knip.json` & `apps/web/package.json` compatibility with Moon:**
  - `build_knip_json` now emits a Moon-compatible `"workspaces"` config (`"."` with `ignoreBinaries` for `noop`, `next`, `playwright`, `vitest`, and conditional `terraform`; `"apps/web"` with scoped `entry`, `project`, and `ignoreDependencies`) and drops the stale `"ignore": [".agents/**"]` entry.
  - `build_app_package_json` omits root-only tool scripts (`lint`, `format`, `format:check`, `verify*`) in monorepo mode, and `mold add terraform` appends `"terraform"` to root `knip.json` `ignoreBinaries`.
  - Scoped `toss/es-toolkit` skill installs to `--skill guide --skill migrate --skill recommend` to avoid pulling maintainer PR/issue-triage skills into consumer apps.
- **`oxfmt`-clean Moon YAML & TOML templates:**
  - Normalized all Moon YAML templates (`.moon/*.yml`, `.moon/tasks/*.yml`, per-project `moon.yml`), `deny.toml`, and `oxfmt.config.ts.tmpl` (`**/.next/**`, `target/**`, `pnpm-lock.yaml`, `Cargo.lock`) to pass `oxfmt --check` out of the box, and ran `pnpm exec oxfmt` automatically after `mold init --install`.
  - Updated `mold hook on-stop` to also format touched `.yml`/`.yaml` files with `oxfmt` and auto-discover Terraform roots (`infra/gcp/`, `infra/*`, `terraform/`, `.`).
- **Multi-crate Cargo workspace (`crates/*`) Moon ergonomics:**
  - Updated `.moon/tasks/rust.yml` to run package-local `cargo fmt -- --check` (avoiding $N\times$ workspace scans), `cargo build` (library-crate safe instead of `--bins`), `mutex: "cargo-target"` to eliminate Cargo build-directory lock contention, and `cargo-nextest` auto-detection.
- **`mold audit` v1.x → v2.x migration & polyglot coverage:**
  - Detects legacy Node `.agents/hooks.json` commands (`node ./hooks/...`) and leftover `.agents/hooks/*.ts` scripts.
  - Flags legacy `.agents/skills/turborepo` (and legacy `add` skills), missing Moon `debug-task` skill, and stale `.turbo`/`TURBO_` references in `.gitignore`, `.dockerignore`, `.oxlintrc.json`, `oxfmt.config.ts`, and `knip.json`.
  - Auto-detects Terraform in `terraform/`, `infra/*`, and `./terraform.tf`, with git-tracking/ignore-aware `terraform.tfstate`/`terraform.tfvars` checks so properly gitignored local files do not false-positive.
  - Traverses Cargo `[workspace].members` (`crates/*`, `services/*`) for `edition = "2024"` / `edition.workspace = true`, `chrono`, and `mod.rs`.
  - Updated Turborepo → Moon migration hints to install `@moonrepo/cli` first (`pnpm add -D -w @moonrepo/cli && pnpm exec moon ...`).
- **Strengthened `mold smoke-test`:**
  - Matrix `[4/4]` now executes `oxfmt --check` on generated Moon YAML/config templates before formatting, verifies `pnpm exec knip` with Knip's Moon plugin, asserts `api:verify-fast` includes `api:deny`, and runs `moon run web:verify-fast`.

---

## [2.1.0] — 2026-12-23

### Changed — 100% Native Rust Toolchain & Antigravity-Only Optimization
- **Migrated Mold itself to a single Edition 2024 Rust CLI (`bin/mold` + `src/**`):**
  - Removed `package.json`, `pnpm-lock.yaml`, `tsconfig.json`, `node_modules/`, `scripts/*.ts`, and copied `.agents/hooks/*.ts` templates completely.
  - Added self-bootstrapping POSIX launcher `bin/mold` (auto-compiles `target/release/mold` silently on first use or after source edits, then executes in ~1ms — zero manual `cargo build` or `cargo install`).
  - Replaced Node-based `.agents/hooks/{post-edit,on-stop}.ts` with native `bin/mold hook {post-edit,on-stop}` (<2ms, **100% Node-free** in standalone Rust and Terraform repos, failing open cleanly with `{}` if Mold is absent).
- **100% Antigravity-Only Optimization:**
  - Trimmed `plugin.json` `suggestedPrompts` from 5 → **3** (matching Antigravity's hard UI cap).
  - Passed explicit `-a antigravity` to every `skills add` command so external agent folders (`.claude/`, `.cursor/`, `.codex/`) are never created.
  - Updated `mold check-skills` to scan Antigravity's `~/.gemini/config/{skills,plugins}` + `{skills,plugins}.json` and workspace `.agents/{skills,plugins}`.
  - Tightened `mold audit` `AGENTS.md` check to Antigravity's exact **`24,000`-byte** rule cap and added `hygiene` checks for stray non-Antigravity agent files.
  - Removed deferred `CLAUDE.md` shim todos across docs.
- **Zero-Command Agent Inference & Leaner Modular Defaults:**
  - Added `mold add <nuqs|drizzle|auth|query|rust-db|rust-cache|terraform>` for incremental mid-project capability promotion.
  - Updated `mold-init/SKILL.md` so Antigravity infers topology, stacks, and opt-ins automatically from natural language (or confirms via 1-click `ask_question` when vague).
  - Kept `es-toolkit` and `foxact` permanently required in Next.js; made `nuqs` recommended & agent-decided (default ON for interactive apps, OFF for static sites); fixed `--no-ui-starters` (`--minimal`) so `knip` passes cleanly.
  - Made Rust Postgres (`--rust-db`: `sqlx`, `jiff-sqlx`, `migrations/`, `testcontainers-modules`) and `--rust-cache` (`moka`) opt-in & agent-decided so base Rust services boot immediately with zero `DATABASE_URL`.
  - Gated GCP Terraform `google_secret_manager_secret.database_url` and `secretmanager.googleapis.com` behind `var.enable_database_secret || var.enable_cloud_sql`.
- **Moved Go to [ROADMAP.md](./ROADMAP.md):**
  - Removed unfinished Go stubs (`--stacks go`, `moon/tasks-go.yml.tmpl`, `shared-go`, `moon-toolchain-go`) and created [ROADMAP.md](./ROADMAP.md) covering Go support, polyglot contracts, `mold upgrade`, and production add-ons.
- **Fixed stale v1.3 / Turborepo doc drift:**
  - Synchronized `SPEC.md`, `README.md`, `toolchain.md` (`skills.dirs` global config note), and template headers to v2.1; tracked `@axe-core/playwright` and `http-body-util` in `sources.json`.

---

## [2.0.0] — 2026-12-23

### Breaking Changes
- **Dropped Turborepo completely in favor of Moon (`titon.dev/moon/docs`):**
  - Removed `turbo.json.tmpl`, `turbo` npm tracking, `vercel/turborepo` skill, and all Turborepo references.
  - Monorepo topology (`--topology monorepo`) now scaffolds Moon v2/v3-compatible configs (`.moon/workspace.yml`, `.moon/toolchains.yml`, scoped `.moon/tasks/*.yml` inheritance, `.prototools`, `.dockerignore`, and per-project `moon.yml` files using local `.moon/cache/schemas/*.json` `$schema` pointers).
  - Installs `moonrepo/moon --skill debug-task` in Moon monorepos (explicitly scoped to `--skill debug-task` to avoid internal Moon repo skills).
  - `scripts/audit-project.ts` now flags legacy `turbo.json` / `"turbo"` dependencies with Moon's `migrate-turborepo` upgrade path (`moon init && moon extension add migrate-turborepo && moon ext migrate-turborepo -- --cleanup`).

### Added
- **Modular Stack Selection (`--stacks nextjs|rust|go`, `--terraform`):**
  - Projects activate only the stacks they need: standalone Next.js (`--topology single --stacks nextjs`), standalone Rust (`--topology single --stacks rust` — zero `package.json`, `pnpm`, Next.js, or Moon), or polyglot Moon monorepos (`--topology monorepo --stacks nextjs,rust`).
- **First-Class Rust Backend Support (`skills/mold-add-rust/` + `scaffold.ts`):**
  - Latest stable Rust (`rust-toolchain.toml`) and latest edition (`edition = "2024"`).
  - Named module layout (`src/routes.rs` + `src/routes/health.rs`, zero `mod.rs`) enforced via `[lints.clippy] mod_module_files = "deny"`, alongside `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `print_stdout = "deny"`, `clippy.toml` test overrides, and `deny.toml` (`cargo-deny` banning `chrono` and `openssl-sys`).
  - Curated crate starter: `axum`, `tokio` (graceful `SIGTERM`/`SIGINT`), `tower-http`, `sqlx` (`tls-rustls` + `postgres` + `migrate`), `jiff` + `jiff-sqlx`, `utoipa` + `utoipa-axum` + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json` with `jiff 1.x` schema compatibility), `moka::future::Cache`, `bon::Builder` / `#[bon::bon]`, `thiserror`, `anyhow`, `tracing` / `tracing-subscriber` (Cloud Logging JSON), `secrecy`, `uuid` v7, and `testcontainers-modules` Postgres integration tests (`tests/api_postgres.rs`).
  - Standalone Rust mode includes Node-free `.githooks/{pre-commit,pre-push}` and a distroless multi-stage `Dockerfile`.
- **GCP Terraform Infrastructure with Setup & Two-Phase Teardown (`skills/mold-add-terraform/` + `--terraform`):**
  - Scaffolds `infra/gcp/` (Cloud Run v2, Artifact Registry, Secret Manager, least-privilege IAM, optional Cloud SQL Postgres) following global `terraform-style-guide`, `terraform-test`, and `gcloud` guardrails.
  - Safe teardown by design: `google_project_service` sets `disable_on_destroy = false`, `var.deletion_protection` defaults to `true` in `prod` / `false` in `dev`, `scripts/setup.sh` runs preflight + plan + confirmation, and `scripts/teardown.sh` performs a two-phase unlock (`deletion_protection=false`) → destroy plan → confirmation → empty-state verification.
  - Offline `mock_provider "google" {}` unit tests (`tests/defaults_unit_test.tftest.hcl`, `tests/validation_unit_test.tftest.hcl`) that run with zero GCP credentials.
- **Stack-Aware Antigravity Hooks & Auto-Detecting Auditor:**
  - `post-edit.ts` and `on-stop.ts` now handle TS/JS, Rust (`.rs`/`.toml`), Terraform (`.tf`/`.tftest.hcl`), and Moon (`moon run :verify-fast --affected`) seamlessly.
  - `audit-project.ts` auto-detects active stacks so non-applicable checks never fire false positives, and validates Moon configs, Rust edition/named-modules/`chrono` ban, and Terraform setup/teardown/state hygiene.
- **Multi-Ecosystem Upstream Refresh (`scripts/check-upstream.ts` + `sources.json`):**
  - Tracks `@moonrepo/cli` (`latest` + `next`), Moon `.mdx` docs + `debug-task` skill, Rust stable channel (`channel-rust-stable.toml`), 22 Rust crates on crates.io (with 24h quarantine and `utoipa` `jiff` feature watching), and Terraform CLI + `hashicorp/google` provider versions.
- **3-Matrix End-to-End Smoke Test (`scripts/smoke-test.ts`):**
  - Verifies standalone Next.js, standalone Rust + GCP Terraform (`cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `terraform fmt/validate/test`), and Moon polyglot monorepo (`moon projects`, `moon task` resolution across `web`, `api`, and `gcp`).

### Upgrading from v1.3 Turborepo Projects to v2.0 Moon
1. Run `moon init && moon extension add migrate-turborepo && moon ext migrate-turborepo -- --cleanup`.
2. Replace `"turbo"` with `"@moonrepo/cli"` in root `package.json` and `pnpm-workspace.yaml` `catalog:`.
3. Add `inheritedBy:` scopes to `.moon/tasks/*.yml` (or copy Mold v2.0 `.moon/tasks/*.yml` templates), add `.moon/cache` to `.dockerignore`, and remove `migrate-turborepo` from `.moon/extensions.yml`.
4. Install `pnpm dlx skills add moonrepo/moon --skill debug-task -p -y` and verify with `node <mold-root>/scripts/audit-project.ts --project .`.

---

## [1.3.1] — 2026-12-23

### Added
- **`cacheComponents: true` incompatibility check in `scripts/audit-project.ts`:** Flags `export const dynamic = "force-dynamic"` under `src/app/**` as a **Critical** finding when `cacheComponents: true` is enabled in `next.config.ts`, directing you to remove it and wrap request-time reads in `<Suspense>`.
- **Symlink CLI regression test in `scripts/smoke-test.ts`:** Invokes `audit-project.ts` through a temporary symlinked plugin directory and asserts non-empty, valid JSON report output.

### Changed
- **Supply-chain quarantine alignment (`minimumReleaseAge: 1440`) in `scripts/check-upstream.ts` & `skills/mold-refresh/SKILL.md`:**
  - Requests the full npm packument (`Accept: "application/json"`) to inspect publish timestamps (`data.time`).
  - Holds back releases younger than 24 hours (`1440` minutes) from `baseline.json`, resolving the newest mature (`>= 24h`) version instead and reporting `< 24h` releases separately under **Quarantined Releases**.
  - Refreshed `baseline.json` to mature releases (`oxlint` `1.98.0`, `oxfmt` `0.83.0`, `jotai` `3.1.0`) and removed the temporary `minimumReleaseAge: 1440` → `0` override in `scripts/smoke-test.ts` so `pnpm test:smoke` proves fresh `pnpm install` succeeds with real 24h quarantine active.
- **Expanded `cacheComponents: true` migration guidance** in the v1.3.0 upgrade checklist below (removing `export const dynamic = "force-dynamic"` and wrapping request-time reads in `<Suspense>`).

### Fixed
- **Symlink-invoked CLI scripts exiting silently (`isDirectRun`):** Updated `scripts/audit-project.ts`, `scripts/scaffold.ts`, and `scripts/check-global-skills.ts` to compare canonical paths via `realpathSync` (with safe fallback), fixing silent exits when Mold is symlinked into `~/.gemini/config/plugins/mold`.

---

## [1.3.0] — 2026-12-23

### Added
- **Deterministic CLIs (zero runtime dependencies, native Node 26+ TypeScript):**
  - `scripts/scaffold.ts` (`pnpm scaffold`): Deterministically scaffolds single-app or Turborepo monorepo Mold projects (`.nvmrc`, `package.json`, `pnpm-workspace.yaml`, configs, hooks, app starters, golden UI primitives, and global-skill-aware project skill commands).
  - `scripts/audit-project.ts` (`pnpm audit`): Automated <200ms Mold v1.3 rule & boundary auditor (global/project skill overlaps, banned deps, exact-pinned `0.x`/`rc` checks, strict `tsconfig.json` flags, `next.config.ts`, `AGENTS.md` size, `playwright.config.ts` production server check, missing `import "server-only"`, cross-feature deep imports, `as unknown as`, unjustified manual memoization, generic `index.ts` barrels).
  - `scripts/smoke-test.ts` (`pnpm test:smoke`): End-to-end verification suite that scaffolds a fresh app into a temp directory and proves `pnpm install`, `oxfmt --check`, `tsc --noEmit`, `oxlint --type-aware --deny-warnings`, `knip`, `vitest`, `verify:fast`, `next build`, lifecycle hook tests, and `audit-project.ts` all pass with zero errors.
- **Complete boilerplate templates under `skills/mold-init/resources/templates/`:**
  - `globals.css.tmpl` (Tailwind CSS v4 `@theme inline` semantic design tokens), `postcss.config.mjs.tmpl`, `vitest.config.ts.tmpl`, `playwright.config.ts.tmpl` (pre-wired to `pnpm build && pnpm start`), `e2e-home.spec.ts.tmpl` (`@axe-core/playwright`), `knip.json.tmpl`, `lefthook.yml.tmpl`, `gitignore.tmpl`, `tsconfig.base.json.tmpl`, `src-starters/app-layout.tsx` (`NuqsAdapter`), `src-starters/app-page.tsx`, `src-starters/env.d.ts`, `src-starters/result.test.ts`, and `src-starters/form.test.ts`.
- **3 Golden React Aria + Tailwind v4 + TanStack Form UI starters** (opt-out via `--minimal`):
  - `src/components/ui/button.tsx`
  - `src/components/ui/text-field.tsx`
  - `src/components/ui/form/form-text-field.tsx`
- **Better Auth starter templates** under `skills/mold-add-auth/resources/` (`auth.ts.tmpl`, `safe-action-authed.ts.tmpl`).
- **Plugin manifest polish:** Added `author`, `repository`, `logo` (`assets/logo.svg`), and bumped `plugin.json` to `1.3.0`.

### Changed
- **Antigravity lifecycle hooks redesigned (`hooks.json.tmpl`, `post-edit.ts`, `on-stop.ts`):**
  - `PostToolUse` (`post-edit.ts`) no longer mutates files mid-turn (eliminating stale `edit_file` target mismatches and 15s type-aware timeout risks). It now records edited file paths into a per-conversation dirty marker under `artifactDirectoryPath/scratch/` in <5ms and ignores failed tool calls (`payload.error`).
  - `Stop` (`on-stop.ts`) skips `verify:fast` immediately on clean Q&A / planning turns (no files edited) and batches `oxlint --fix` + `oxfmt` + `pnpm -s verify:fast` once at turn end when files were modified.
  - Fixed `on-stop.ts` workspace root fallback (`payload.cwd ?? payload.workspacePaths?.[0] ?? dirname(process.cwd())`).
- **Oxlint & `@shadcn/lint` template upgraded (`.oxlintrc.json.tmpl`):**
  - Enabled all 6 upstream `@shadcn/lint` rules (`no-restyle` with `allow: ["layout"]`, `no-raw-colors`, `no-arbitrary-values` with `allow: ["layout"]`, `no-inline-styles`, `require-static-classes`, `no-unknown-classes`) plus the required `**/src/components/ui/**/*.{ts,tsx}` override disabling `no-restyle`, `no-arbitrary-values`, and `require-static-classes`.
  - Added client→server import restriction on `**/src/components/**/*.{ts,tsx}` banning `#/server/*`, `**/server/**`, and `#/env/server*`.
  - Prefixed all config/script/e2e/ignore globs with `**/` for full Turborepo monorepo compatibility.
- **Next.js 16.5 & TypeScript config templates:**
  - `next.config.ts.tmpl` now enables `cacheComponents: true` and `partialPrefetching: true` so `'use cache'` works out of the box, and documents `babel-plugin-react-compiler` for the non-Rust fallback.
  - `tsconfig.json.tmpl` includes `*.config.ts`, `scripts/**/*.ts`, `.agents/hooks/**/*.ts`, `e2e/**/*.{ts,tsx}`, and `.next/dev/types/**/*.ts`, plus Next.js's mandatory `allowJs`, `incremental`, `esModuleInterop`, `resolveJsonModule` so `next build` never mutates `tsconfig.json`.
  - `oxfmt.config.ts.tmpl` parameterizes `sortTailwindcss.stylesheet` for single-app vs. monorepo and ignores build/skill directories.
  - `turbo.json.tmpl` adds `format:check`, `knip`, `test:changed`, `e2e`, and `verify:fast` tasks.
- **Upstream drift & global skill scripts:**
  - `check-global-skills.ts` excludes `plugin:mold` by default (preventing self-drift) and reads `.agents/skills.json`.
  - `check-upstream.ts` now detects pnpm 12 native skills via jsDelivr's flat file tree (`drizzle-kit` → `["drizzle"]`), tracks GitHub `skillRepos` commit SHAs, fetches Oxc `.md` endpoints instead of noisy VitePress `.html`, and splits machine-local global skills into gitignored `.mold-local.json` so `baseline.json` stays portable.
  - Refreshed `baseline.json` to latest upstream (`oxlint` `1.99.0`, `oxfmt` `0.84.0`, `jotai` `3.1.1`).

### Fixed
- **Security — `authedAction` fail-open bug:** `src/lib/safe-action.ts` now throws `ActionError("AUTH_NOT_CONFIGURED")` until `mold-add-auth` wires real session verification (previously passed unauthenticated calls through with `ctx: {}`).
- **TypeScript — `applyServerErrors` contravariance bug:** Changed `formApi` parameter to a bivariant `ServerErrorMapTarget` method signature so real `@tanstack/react-form` `FormApi` instances pass `strictFunctionTypes`, and fixed nested object/array `validationErrors` dropping.
- **Next.js — `NEXT_PUBLIC_*` client env inlining:** `src/env/client.ts` now uses dot notation (`process.env.NEXT_PUBLIC_APP_URL`) backed by `src/env/env.d.ts` instead of bracket notation.
- **pnpm 12.30+ compatibility:** Removed non-empty `skills.dirs` from project `pnpm-workspace.yaml` (pnpm 12 requires `skills.dirs` in global `config.yaml`) and added `allowBuilds: { lefthook: true }` so `pnpm install` does not fail with `ERR_PNPM_IGNORED_BUILDS`.
- **Fresh-repo `verify:fast` failure:** `test` and `test:changed` now pass `--passWithNoTests` and fall back gracefully when a new repo has no git `HEAD` commit yet.

---

### Upgrading to v1.3.0 (Humans & AI Agents)

#### 1. Updating the Mold Plugin Itself
If you linked Mold globally (`~/.gemini/config/plugins/mold -> <repo>`):
```bash
cd /path/to/mold
git pull origin main
pnpm typecheck
pnpm check:upstream   # optional: verifies zero drift against v1.3.0 baseline
```
Antigravity picks up the updated skills automatically on the next turn. If you want the new plugin icon (`assets/logo.svg`) and `1.3.0` metadata to appear in **Customizations → Plugins**, refresh the UI or restart the desktop app.

#### 2. Upgrading an Existing Mold v1.0–v1.2 Project to v1.3.0
Agents (or developers) upgrading an existing repository should apply these steps in order:

1. **Run the automated auditor** to see your exact gap list:
   ```bash
   node <mold-root>/scripts/audit-project.ts --project .
   ```
2. **Update Antigravity lifecycle hooks** (copy from `skills/mold-init/resources/templates/`):
   - Replace `.agents/hooks.json` with `hooks.json.tmpl`.
   - Replace `.agents/hooks/post-edit.ts` and `.agents/hooks/on-stop.ts`.
3. **Fix security & form helpers in `src/lib/`:**
   - In `src/lib/safe-action.ts`: if Better Auth is **not** wired yet, replace `return next({ ctx: {} })` in `authedAction` with `throw new ActionError("AUTH_NOT_CONFIGURED", ...)` so unauthenticated calls fail closed.
   - In `src/lib/form.ts`: update `applyServerErrors` to accept `ServerErrorMapTarget` (bivariant method signature) and flatten nested `_errors` paths.
4. **Update `src/env/` for static dot notation:**
   - Add `src/env/env.d.ts` declaring your `NEXT_PUBLIC_*` keys on `NodeJS.ProcessEnv`.
   - Update `src/env/client.ts` to read `process.env.NEXT_PUBLIC_*` with dot notation.
5. **Update toolchain configs:**
   - `pnpm-workspace.yaml`: remove non-empty `skills.dirs` (move `skills.dirs: [".agents/skills"]` to global `~/.config/pnpm/config.yaml`), add `lefthook: true` under `allowBuilds:`, and exact-pin `"server-only": "0.0.1"` + all `0.x`/`rc` packages in `catalog:`.
   - `next.config.ts`: add `cacheComponents: true` and `partialPrefetching: true`.
     1. Remove `export const dynamic = "force-dynamic"` from layouts, pages, and route handlers (incompatible with `cacheComponents: true`).
     2. Wrap async dynamic layouts/pages (e.g., session gates or `cookies()` / `headers()` / `getSession()` / `searchParams` readers) in `<Suspense>` so static shells can prerender cleanly.
   - `tsconfig.json`: add `allowJs: true`, `incremental: true`, `esModuleInterop: true`, `resolveJsonModule: true`, and extend `include` with `*.config.ts`, `scripts/**/*.ts`, `.agents/hooks/**/*.ts`, `e2e/**/*.{ts,tsx}`, and `.next/dev/types/**/*.ts`.
   - `.oxlintrc.json`: enable the full 6-rule `@shadcn/lint` policy, add the `**/src/components/ui/**/*.{ts,tsx}` override, add the `**/src/components/**/*.{ts,tsx}` server-import restriction, and prefix globs with `**/` if using Turborepo.
   - `package.json`: update `test` to `vitest run --passWithNoTests` and `test:changed` to fall back when `HEAD` does not exist yet.
6. **Verify:**
   ```bash
   pnpm format && pnpm verify:fast
   node <mold-root>/scripts/audit-project.ts --project .
   ```

---

## [1.0.0] — 2026-12-20

- Initial release of the Mold Antigravity plugin (`mold-init`, `mold-add-drizzle`, `mold-add-auth`, `mold-audit`, `mold-refresh`), strict Oxc/TypeScript/Next.js templates, `scripts/check-global-skills.ts`, and `scripts/check-upstream.ts`.
