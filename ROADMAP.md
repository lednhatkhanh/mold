# Mold Roadmap

This document tracks planned stacks, capabilities, and Antigravity-native workflows for future versions of **Mold**.

## Guiding Principles & Non-Goals

- **Antigravity-only:** Mold is built exclusively for Google Antigravity (`~/.gemini/config/`, `.agents/`, camelCase protojson hooks, `ask_question`, and `-a antigravity` skills). No cross-agent shims (`CLAUDE.md`, `.cursor/`, `.codex/`).
- **Zero-command conversational UX:** Users should never have to memorize CLI flags or build commands. Describe what you are building in plain English, let the agent infer capabilities, and let `bin/mold` handle deterministic execution.
- **Zero global context pollution:** Keep the plugin root free of always-on `rules/AGENTS.md` and global `hooks.json`.
- **Modular & lean by default:** Never require a database, cache, monorepo tool, or Node.js runtime unless the project actually uses it.

---

## Milestone 1 — First-Class Go Backend & BFF (`mold-add-go` / `--stacks go`)

> Status: **Planned** (removed unfinished Moon Go stubs from v2.1 until full templates, auditor checks, and smoke tests ship together).

- **Topologies:**
  - Standalone Go service (`--topology single --stacks go`, 100% Node-free & Rust-free).
  - Moon monorepo Go service (`services/<name>`, `go.work` when multi-module, `.moon/tasks/go.yml`, `shared-go` tag relationship).
- **Skill Reuse (Zero Duplicates):**
  - Reuse global Antigravity `go`, `go-spec-reviewer`, `postgres`, `docker-build-strategies` skills and `gopls` MCP.
- **Core Stack (Stateless by Default):**
  - Modern Go (`>= 1.27`), stdlib `net/http` (`ServeMux` routing + middleware), structured `log/slog` (Cloud Logging JSON), graceful `signal.NotifyContext`, `golangci-lint` v2 + `govulncheck`, distroless `gcr.io/distroless/static-debian12:nonroot` `Dockerfile`, and `.githooks/`.
- **Agent-Decided Opt-Ins (`mold add go-db`, `mold add go-rpc`):**
  - `go-db`: `pgx/v5` + `sqlc` + SQL migrations + Testcontainers-Go Postgres integration tests.
  - `go-rpc`: ConnectRPC / OpenAPI contract generation.
- **Auditor & Refresh Integration:**
  - `mold audit` Go rules (no `panic` in HTTP handlers, no unchecked errors, `go vet` / `golangci-lint` config hygiene).
  - `mold check-upstream` tracking Go stable releases and core Go modules.

---

## Milestone 2 — Polyglot Contracts & Local Dev Composition *(Shipped in v2.3.0)*

- **Build-Time OpenAPI → TypeScript Contracts (`packages/contracts/`):** *(Shipped in v2.3.0; migrated to Orval in v2.3.1 — `services/api` pure `openapi_spec()` + `src/bin/export_openapi.rs` zero-DB export, `packages/contracts/` with Orval native Fetch client + 100% TypeScript 7 Go native, `--contracts` flag, and `mold add contracts`.)*
- **Opt-In Local Dev Compose (`mold add compose`):** *(Shipped in v2.3.0 — canonical `compose.yaml` with pinned Postgres 17 + optional `--redis` Valkey 8, native healthchecks, `.env.example`, and `mold audit` hygiene checks.)*
- **Automated Repo Upgrades (`mold upgrade` / `mold sync-harness`):** *(Shipped in v2.2.0 — non-destructive `.agents/hooks.json`, `.prototools`, `.moon/toolchains.yml`, `.moon/tasks/*.yml`, `--cleanup-legacy`, and `--catalog` sync with `--dry-run`.)*

---

## Milestone 3 — Antigravity-Native Power Features *(Shipped in v2.3.0)*

- **Isolated `mold-auditor` Subagent (`agents/mold-auditor.md`):** *(Shipped in v2.3.0 — read-only Antigravity plugin subagent running `bin/mold audit --json` + focused stack reviews in a separate context window.)*
- **Optional `PreToolUse` Safety Guardrails:** *(Shipped in v2.3.0 — `pre-tool-safety-guard` in `.agents/hooks.json` with `"enabled": false` by default, opt-in via `--safety-hooks` / `mold add safety-hooks`, backed by native `mold hook pre-tool`.)*

---

## Milestone 4 — Opt-In Production & Platform Modules (`mold add <addon>`)

- **Observability (`otel`):** OpenTelemetry tracing & metrics across Next.js (`@vercel/otel` / OTLP), Rust (`tracing-opentelemetry` + `opentelemetry-otlp`), and Go → GCP Cloud Trace / Cloud Logging.
- **Distributed Cache & Rate Limiting (`redis`):** Valkey / Upstash Redis wiring for rate limiting and Better Auth secondary storage.
- **Background Workers & Schedules (`jobs`):** Cloud Run Jobs + Cloud Scheduler Terraform module, plus Postgres-backed queues (`pgmq` / `apalis` in Rust).
- **Security Headers & CSP (`csp`):** Strict nonce-based Content-Security-Policy & security headers template in Next.js `proxy.ts`.
- **Keyless CI/CD (`ci-github`):** GitHub Actions templates using Moon affected graph (`moon ci`), Rust build cache, `cargo-deny`, and GCP Workload Identity Federation (OIDC, zero long-lived JSON keys).
- **Hybrid Deployments:** Next.js on Vercel + Rust/Go APIs on GCP Cloud Run.
