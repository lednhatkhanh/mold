---
name: mold-add-rust
description: >-
  Scaffolds or adds a Mold v3.1 Rust backend service (Axum, Tokio, Utoipa + Scalar,
  Jiff, Bon, Edition 2024, named module layout via clippy::mod_module_files; agent-decided opt-in
  SQLx Postgres + jiff-sqlx + Testcontainers and Moka cache) as either a 100%
  Node-free standalone Rust repo or a service inside a Moon monorepo. Use when
  creating a Rust Axum backend service or promoting SQLx Postgres / Moka cache capabilities (even if Mold is not mentioned).
---

# mold-add-rust

Scaffold or evolve a production-grade **Rust backend service** following Mold v3.1 standards and your global `rust-best-practices` / `rust-review` skills (never duplicate those skills into `.agents/skills/`).

## Stack Baseline

- **Toolchain & Edition:** Latest stable Rust (`rust-toolchain.toml` + `edition = "2024"`).
- **Module Style:** Named module files (`src/routes.rs` + `src/routes/health.rs`) enforced via `[lints.clippy] mod_module_files = "deny"` — **zero `mod.rs` files**.
- **Core Crates (Always Included — Boots with Zero `DATABASE_URL`):**
  - HTTP & async: `axum`, `tokio` (graceful `SIGTERM`/`SIGINT`), `tower-http` (`trace`, `cors`, `timeout`, `request-id`, `compression-gzip`, `catch-panic`).
  - Date & Time: `jiff` (`serde`) as the default date/time crate.
  - OpenAPI: `utoipa` (`axum_extras`, `uuid`) + `utoipa-axum` (`OpenApiRouter` + `routes!(...)`) + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json`). Use `#[schema(value_type = String, format = DateTime)]` on `jiff::Timestamp` fields while on `jiff 1.x`.
  - Builders, Errors & Observability: `bon`, `thiserror` (RFC 9457 `AppError` → `IntoResponse`), `anyhow` (startup context), `tracing` + `tracing-subscriber` (`json` for Cloud Logging), `secrecy` (`SecretString`), `uuid` (`v7`).
- **Agent-Decided Opt-In Capabilities:**
  - **`--rust-db` / `mold add rust-db`:** `sqlx` (`runtime-tokio`, `tls-rustls`, `postgres`, `migrate`, `macros`, `uuid`) + `jiff-sqlx` (`postgres`) + `migrations/0001_init.sql` + `testcontainers-modules` (`postgres`) integration tests. Enable automatically when the service persists/queries relational data; omit for stateless proxies, webhooks, or workers.
  - **`--rust-cache` / `mold add rust-cache`:** `moka` (`future` — `moka::future::Cache`) in `AppState`. Enable automatically for read-heavy lookups, JWKS/auth caching, or DB read-through hot paths; omit for simple CRUD or write-only pipelines.
- **Safety & Lints:** `unsafe_code = "forbid"` by default (plus `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, and `clippy::multiple_unsafe_ops_per_block = "deny"`). If FFI/low-level code genuinely requires `unsafe`, relax only that crate to `"deny"`, keep one operation per `unsafe` block, and document invariants with `// SAFETY:`.
- **OpenAPI Export (Zero DB):** `src/openapi.rs` exposes pure `openapi_spec() -> utoipa::openapi::OpenApi`, and `src/bin/export_openapi.rs` writes `openapi.json` without a live database (powers `mold add contracts`).
- **Multi-Crate Cargo Workspaces (`crates/*`) + Moon:**
  - Tag library crates (`crates/*-core`, `crates/*-db`) with `layer: "library"` and `tags: ["shared-rust"]`, and runnable services (`crates/*-api`, `services/api`) with `layer: "application"` and `tags: ["backend"]`.
  - `.moon/tasks/rust.yml` runs package-local `cargo fmt -- --check` (avoiding duplicate workspace-wide fmt runs), serializes `lint`/`build`/`test-unit`/`test` with `mutex: "cargo-target"` (avoiding `target/` lock contention), and auto-prefers `cargo-nextest` when installed.
  - `.moon/tasks/tag-backend.yml` wires `cargo deny check` (`runFromWorkspaceRoot: true`, `mutex: "cargo-deny"`) into `backend` `:verify-fast` once per workspace.

## Steps

### 1. Scaffold or promote via `bin/mold`

Resolve the Mold plugin root (two directories above this `SKILL.md`):

- **New standalone Rust backend (100% Node-free):**
  ```bash
  <mold-root>/bin/mold init \
    --target . \
    --topology single \
    --stacks rust \
    [--rust-db] [--rust-cache] [--terraform]
  ```
- **Adding Rust into a Moon monorepo:**
  ```bash
  <mold-root>/bin/mold init \
    --target . \
    --topology monorepo \
    --stacks nextjs,rust \
    [--rust-db] [--rust-cache] [--terraform]
  ```
- **Promoting an existing stateless Rust service mid-project:**
  ```bash
  <mold-root>/bin/mold add rust-db [rust-cache] --target .
  ```

### 2. Verify before handoff

1. Fast check:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --all-targets --all-features -- -D warnings
   cargo test --lib --bins
   ```
2. Integration test (when `--rust-db` is enabled and Docker is running):
   ```bash
   cargo test --test api_postgres
   ```
3. Run `<mold-root>/bin/mold audit --project .` and confirm **zero** Critical/Recommended findings.
