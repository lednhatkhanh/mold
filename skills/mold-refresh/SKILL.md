---
name: mold-refresh
description: >-
  On-demand workflow to check upstream versions (Node LTS, pnpm, npm dist-tags,
  Moon CLI/docs, Rust stable + crates.io, Terraform + hashicorp/google provider,
  pnpm 12 native skills), official AI docs, global Antigravity skill drift, and
  ecosystem best practices, then produce a Refresh Review Proposal for user
  approval before updating Mold. Use when the user asks to refresh, update, or
  check Mold against upstream.
---

# mold-refresh

On-demand maintenance workflow for Mold (no scheduled job). **Never** silently edit Mold files or advance `baseline.json` — always present a **Refresh Review Proposal** and wait for explicit user approval first.

## Steps

### 1. Run upstream drift check

Resolve the Mold plugin root (two directories above this `SKILL.md`) and run:

```bash
<mold-root>/bin/mold check-upstream
```

> **Supply-chain quarantine alignment (`minimumReleaseAge: 1440`):** `check-upstream` checks npm and crates.io publish timestamps using `jiff` and **never** proposes bumping `baseline.json` to releases younger than 24 hours (`1440` minutes).

### 2. Inspect changed sources & re-evaluate best practices

For every section that changed — **plus a proactive ecosystem best-practice pass**:
- **Moon (Titon):** Has `@moonrepo/cli` v3 graduated from `next` to `latest`? Did `.moon/` schemas, `debug-task`, or `moon mcp` protocol support change?
- **Rust & Crates:** Did stable Rust or the latest Rust edition advance? Did `utoipa` ship a native `jiff_1` feature (tracked via `watchedFeatures`) so `#[schema(value_type = ...)]` workarounds can be simplified? Did `axum`, `sqlx`, `jiff`, `jiff-sqlx`, `moka`, `bon`, or `testcontainers` have breaking changes?
- **Terraform & GCP:** Did Terraform CLI or `hashicorp/google` release a new major/minor affecting `deletion_protection`, Cloud Run v2, or `mock_provider` tests?
- **Next.js / Oxc / TypeScript / pnpm 12:** Are `typescript` and `oxlint-tsgolint` still minor-aligned? Did `oxfmt` or `drizzle-orm` move out of 0.x/RC? Did any package newly ship pnpm 12 native skills?
- **Antigravity global skill drift:** Did the user install a new global skill under `~/.gemini/config/` that Mold should stop reinstalling per-project, or are there duplicate global skills?

### 3. Present a Refresh Review Proposal

Respond with a concise structured proposal grouped into:
1. **Runtime & Toolchain Releases** (Node LTS, Rust stable/edition, Terraform + Google provider, `@moonrepo/cli`)
2. **npm Package & Rust Crate Changes** (plus any Quarantined `< 24h` releases)
3. **AI Skills & pnpm-Native Skills Changes**
4. **Documentation & Config Template Updates**
5. **Best-Practice Re-evaluation**
6. **Global Skill Drift** & **Fetch Errors / Moved URLs**

### 4. Apply only approved changes

Wait for the user's decision. Only after approval:
1. Update `SPEC.md`, `sources.json`, templates, and affected skills.
2. Re-seed the baseline:
   ```bash
   <mold-root>/bin/mold check-upstream --write-baseline
   ```
3. Run `cargo clippy --manifest-path <mold-root>/Cargo.toml --all-targets --all-features -- -D warnings && <mold-root>/bin/mold smoke-test` to prove all matrices pass end-to-end.
4. Re-run `<mold-root>/bin/mold check-upstream` to confirm zero drift.
