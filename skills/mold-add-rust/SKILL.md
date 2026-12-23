---
name: mold-add-rust
description: >-
  Scaffolds or adds a Mold v2.0 Rust backend service (Axum, SQLx, Tokio, Utoipa +
  Scalar, Jiff + jiff-sqlx, Moka, Bon, Testcontainers Postgres, Edition 2024, named
  module layout banning mod.rs) as either a standalone Rust repo (zero Node/Next.js)
  or a service inside a Moon monorepo. Use when creating a Rust backend or adding
  Rust to an existing Mold workspace.
---

# mold-add-rust

Scaffold or add a production-grade **Rust backend service** following Mold v2.0 standards and your global `rust-best-practices` / `rust-review` skills (never duplicate those skills into `.agents/skills/`).

## Stack Baseline

- **Toolchain & Edition:** Latest stable Rust (`rust-toolchain.toml` + `edition = "2024"`).
- **Module Style:** Named module files (`src/routes.rs` + `src/routes/health.rs`) enforced via `[lints.clippy] mod_module_files = "deny"` — **zero `mod.rs` files**.
- **Core Crates:**
  - HTTP & async: `axum`, `tokio` (with graceful `SIGTERM`/`SIGINT` shutdown), `tower-http` (`trace`, `cors`, `timeout`, `request-id`, `compression-gzip`, `catch-panic`).
  - Database: `sqlx` (`runtime-tokio`, `tls-rustls`, `postgres`, `migrate`, `macros`, `uuid`) + `jiff-sqlx` (`postgres`).
  - Date & Time: `jiff` (`serde`) — **never** `chrono` or `time` (banned in `deny.toml` and `audit-project.ts`).
  - OpenAPI: `utoipa` (`axum_extras`, `uuid`) + `utoipa-axum` (`OpenApiRouter` + `routes!(...)`) + `utoipa-scalar` (`/docs` + `/api-docs/openapi.json`). Use `#[schema(value_type = String, format = DateTime)]` on `jiff::Timestamp` fields (do **not** enable `utoipa`'s `jiff_0_2` feature while on `jiff 1.x`).
  - Cache & Builders: `moka` (`future` — `moka::future::Cache`) and `bon` (`#[derive(bon::Builder)]` / `#[bon::bon]`).
  - Errors & Observability (`blessed.rs`): `thiserror` (RFC 9457 `AppError` → `IntoResponse`), `anyhow` (startup context), `tracing` + `tracing-subscriber` (`json` for Cloud Logging), `secrecy` (`SecretString`), `uuid` (`v7`).
  - Integration Testing: `testcontainers-modules` (`postgres`) + `sqlx::migrate!("./migrations")` + `tower::ServiceExt::oneshot`.

## Steps

### 1. Choose standalone vs. Moon monorepo placement

- **Standalone Rust backend (no Next.js / no Moon):**
  ```bash
  node <mold-root>/scripts/scaffold.ts \
    --target . \
    --topology single \
    --stacks rust \
    [--terraform]
  ```
  - Generates a 100% Node-free Cargo project at repo root + `.githooks/{pre-commit,pre-push}` (enable via `git config core.hooksPath .githooks`).
- **Adding Rust into a Moon monorepo:**
  - Run `scaffold.ts --topology monorepo --stacks nextjs,rust` (or `--stacks rust` for a multi-crate Rust monorepo).
  - Ensure `.moon/toolchains.yml` has the `rust:` block, `.moon/tasks/rust.yml` exists, and `services/api/moon.yml` declares `language: 'rust'` and `tags: ['backend', 'rust']`.

### 2. Verify before handoff

1. Fast check:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --all-targets --all-features -- -D warnings
   cargo test --lib --bins
   ```
2. Integration test (when Docker is running):
   ```bash
   cargo test --test api_postgres
   ```
3. Run `node <mold-root>/scripts/audit-project.ts --project .` and confirm **zero** Critical/Recommended findings.
