//! Command-line interface definitions for `mold`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Antigravity-only polyglot project blueprint CLI.
#[derive(Debug, Parser)]
#[command(name = "mold", version, about)]
pub struct Cli {
    /// Override the Mold plugin root directory.
    #[arg(long, global = true)]
    pub mold_root: Option<PathBuf>,

    /// Subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Supported `mold` subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Deterministically scaffold a new Mold project (alias for `scaffold`).
    Init(ScaffoldArgs),
    /// Deterministically scaffold a new Mold project.
    Scaffold(ScaffoldArgs),
    /// Incrementally add an opt-in capability to an existing Mold project.
    Add(AddArgs),
    /// Non-destructively sync harness, Moon tasks, and toolchains in an existing repo.
    #[command(visible_alias = "sync-harness")]
    Upgrade(UpgradeArgs),
    /// Audit an existing repository against Mold standards.
    Audit(AuditArgs),
    /// Scan Antigravity global and project skills for duplicates or overlaps.
    CheckSkills(CheckSkillsArgs),
    /// Check upstream runtimes, packages, crates, Terraform, docs, and skill repos.
    CheckUpstream(CheckUpstreamArgs),
    /// Antigravity lifecycle hook handler (`post-edit` / `on-stop`).
    Hook(HookArgs),
    /// Run end-to-end smoke tests across all supported Mold matrices.
    SmokeTest(SmokeTestArgs),
}

/// Repository topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Topology {
    /// Single-stack repository (zero Moon overhead).
    Single,
    /// Polyglot Moon monorepo (`.moon/` workspace).
    Monorepo,
}

/// Supported application stacks in Mold v2.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ValueEnum)]
pub enum Stack {
    /// Next.js App Router + TypeScript.
    Nextjs,
    /// Rust Axum backend service (Edition 2024).
    Rust,
}

/// Capabilities that can be added incrementally via `mold add`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ValueEnum)]
pub enum Capability {
    /// URL search-param state (`nuqs` + `NuqsAdapter`) for Next.js.
    Nuqs,
    /// Drizzle ORM + `drizzle-kit` for Next.js.
    Drizzle,
    /// Better Auth + `authedAction` wiring for Next.js.
    Auth,
    /// TanStack Query v5 for Next.js.
    Query,
    /// PostgreSQL (`sqlx` + `jiff-sqlx` + `migrations/` + Testcontainers) for Rust.
    RustDb,
    /// Async in-memory cache (`moka::future::Cache`) for Rust.
    RustCache,
    /// GCP Terraform (`infra/gcp/`) with setup & two-phase teardown.
    Terraform,
    /// Build-time OpenAPI -> TypeScript contracts package (`packages/contracts/`).
    Contracts,
    /// Opt-in local dev `compose.yaml` (Postgres + optional `--redis` Valkey).
    Compose,
    /// Enable opt-in `PreToolUse` destructive-command safety guard in `.agents/hooks.json`.
    SafetyHooks,
}

/// Arguments for `mold init` / `mold scaffold`.
#[derive(Debug, Clone, Args)]
pub struct ScaffoldArgs {
    /// Target directory to scaffold into.
    #[arg(long, default_value = ".")]
    pub target: PathBuf,

    /// Project name (defaults to target directory basename).
    #[arg(long)]
    pub name: Option<String>,

    /// Repository topology (`single` or `monorepo`).
    #[arg(long, value_enum, default_value_t = Topology::Single)]
    pub topology: Topology,

    /// Active stacks (comma-separated: `nextjs`, `rust`).
    #[arg(long = "stacks", alias = "stack", value_enum, value_delimiter = ',', default_values_t = [Stack::Nextjs])]
    pub stacks: Vec<Stack>,

    /// Include `nuqs` URL state + `NuqsAdapter` in Next.js (recommended for interactive apps).
    #[arg(long)]
    pub nuqs: bool,

    /// Include Drizzle ORM + `drizzle-kit` in Next.js.
    #[arg(long)]
    pub drizzle: bool,

    /// Include Better Auth in Next.js.
    #[arg(long)]
    pub auth: bool,

    /// Include TanStack Query v5 in Next.js.
    #[arg(long)]
    pub query: bool,

    /// Include PostgreSQL (`sqlx`, `jiff-sqlx`, migrations, Testcontainers) in Rust.
    #[arg(long)]
    pub rust_db: bool,

    /// Include `moka::future::Cache` in Rust.
    #[arg(long)]
    pub rust_cache: bool,

    /// Include GCP Terraform infrastructure (`infra/gcp/`).
    #[arg(long)]
    pub terraform: bool,

    /// Include build-time OpenAPI -> TypeScript contracts (`packages/contracts/`) in Moon monorepos.
    #[arg(long)]
    pub contracts: bool,

    /// Include local dev `compose.yaml` (Postgres with healthcheck + `.env.example`).
    #[arg(long)]
    pub compose: bool,

    /// Add Valkey/Redis service alongside Postgres in `compose.yaml`.
    #[arg(long)]
    pub redis: bool,

    /// Enable the opt-in `PreToolUse` destructive-command safety guard in `.agents/hooks.json`.
    #[arg(long)]
    pub safety_hooks: bool,

    /// Skip the 3 sample React Aria UI starter components (keeps core deps & clean `knip`).
    #[arg(long, alias = "minimal")]
    pub no_ui_starters: bool,

    /// Overwrite existing files.
    #[arg(long)]
    pub force: bool,

    /// Run `pnpm install` after scaffolding Next.js.
    #[arg(long)]
    pub install: bool,

    /// Run computed Antigravity-only project skill install commands.
    #[arg(long)]
    pub skills: bool,
}

/// Arguments for `mold add`.
#[derive(Debug, Clone, Args)]
pub struct AddArgs {
    /// Target project directory.
    #[arg(long, default_value = ".")]
    pub target: PathBuf,

    /// Capabilities to add (e.g. `nuqs`, `rust-db`, `rust-cache`, `terraform`).
    #[arg(value_enum, required = true)]
    pub capabilities: Vec<Capability>,

    /// Include Valkey/Redis alongside Postgres when adding `compose`.
    #[arg(long)]
    pub redis: bool,

    /// Path to the Rust API crate (e.g. `services/api` or `crates/tracker-api`) for `contracts` or Rust capabilities.
    #[arg(long)]
    pub api_path: Option<PathBuf>,

    /// Overwrite existing files when adding templates.
    #[arg(long)]
    pub force: bool,

    /// Run `pnpm install` / skill install commands automatically.
    #[arg(long)]
    pub install: bool,
}

/// Arguments for `mold upgrade` (`mold sync-harness`).
#[derive(Debug, Clone, Args)]
pub struct UpgradeArgs {
    /// Target project directory to upgrade.
    #[arg(long, default_value = ".")]
    pub target: PathBuf,

    /// Preview planned changes without writing or deleting any files.
    #[arg(long)]
    pub dry_run: bool,

    /// Also update existing `pnpm-workspace.yaml` catalog versions from `baseline.json`.
    #[arg(long)]
    pub catalog: bool,

    /// Remove legacy Mold v1.x Node hooks, unscoped `es-toolkit` maintainer skills, and stale `skills-lock.json` entries.
    #[arg(long)]
    pub cleanup_legacy: bool,

    /// Enable the opt-in `PreToolUse` destructive-command safety guard in `.agents/hooks.json`.
    #[arg(long)]
    pub safety_hooks: bool,
}

/// Arguments for `mold audit`.
#[derive(Debug, Clone, Args)]
pub struct AuditArgs {
    /// Project directory to audit.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,

    /// Emit JSON report instead of Markdown.
    #[arg(long)]
    pub json: bool,
}

/// Arguments for `mold check-skills`.
#[derive(Debug, Clone, Args)]
pub struct CheckSkillsArgs {
    /// Optional workspace project path to check for overlaps against global skills.
    #[arg(long)]
    pub project: Option<PathBuf>,

    /// Emit JSON report instead of Markdown.
    #[arg(long)]
    pub json: bool,

    /// Include Mold's own skills in the global scan.
    #[arg(long)]
    pub include_self: bool,
}

/// Arguments for `mold check-upstream`.
#[derive(Debug, Clone, Args)]
pub struct CheckUpstreamArgs {
    /// Write refreshed `baseline.json` and `.mold-local.json`.
    #[arg(long)]
    pub write_baseline: bool,

    /// Emit JSON drift report instead of Markdown.
    #[arg(long)]
    pub json: bool,
}

/// Antigravity lifecycle hook event subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HookEvent {
    /// `PreToolUse` (`run_command`) opt-in safety confirmation guard.
    PreTool,
    /// `PostToolUse` (`edit_file|write_file`) dirty-file tracker.
    PostEdit,
    /// `Stop` batched formatter + fast verification gate.
    OnStop,
}

/// Arguments for `mold hook`.
#[derive(Debug, Clone, Args)]
pub struct HookArgs {
    /// Which Antigravity hook event to execute.
    #[arg(value_enum)]
    pub event: HookEvent,
}

/// Arguments for `mold smoke-test`.
#[derive(Debug, Clone, Args)]
pub struct SmokeTestArgs {
    /// Keep temporary directories on disk after a successful smoke test.
    #[arg(long)]
    pub keep: bool,
}
