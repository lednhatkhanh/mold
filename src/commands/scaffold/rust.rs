//! Rust Axum backend scaffolding (stateless core + opt-in `sqlx` Postgres & `moka` cache).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;

use crate::commands::check_upstream::PortableBaseline;

use super::contracts::build_api_moon_yml;
use super::templates::{FileMode, TemplateWriter, crate_major_minor};

/// Parameters describing a Rust backend service to scaffold or promote.
#[derive(Debug)]
pub struct RustScaffoldSpec<'a> {
    /// Directory containing Rust templates (`skills/mold-add-rust/resources/templates`).
    pub rust_templates: &'a Path,
    /// Repository root directory.
    pub root: &'a Path,
    /// Crate root directory (`services/api` in monorepo or repository root in single mode).
    pub rust_root: &'a Path,
    /// Cargo package name (kebab-case).
    pub crate_name: &'a str,
    /// Rust crate identifier (snake_case).
    pub crate_ident: &'a str,
    /// Target Rust toolchain version (e.g. `1.100.1`).
    pub rust_version: &'a str,
    /// Target Rust edition (e.g. `2024`).
    pub rust_edition: &'a str,
    /// Portable upstream version baseline.
    pub baseline: &'a PortableBaseline,
    /// Whether this service lives inside a Moon/Cargo workspace.
    pub is_monorepo: bool,
    /// Enable `sqlx` PostgreSQL + `jiff-sqlx` + migrations + Testcontainers.
    pub with_db: bool,
    /// Enable `moka::future::Cache`.
    pub with_cache: bool,
    /// Wire `export-openapi` task into `services/api/moon.yml`.
    pub with_contracts: bool,
    /// Token replacement table for `.tmpl` files.
    pub replacements: &'a BTreeMap<&'a str, String>,
}

pub(super) fn scaffold_rust(
    spec: &RustScaffoldSpec<'_>,
    writer: &mut TemplateWriter,
) -> Result<()> {
    writer.write_rendered(
        &spec.root.join("rust-toolchain.toml"),
        &format!(
            "[toolchain]\nchannel = \"{}\"\ncomponents = [\"rustfmt\", \"clippy\"]\n",
            spec.rust_version
        ),
        FileMode::Regular,
    )?;
    writer.copy_template(
        &spec.rust_templates.join("clippy.toml"),
        &spec.root.join("clippy.toml"),
        spec.replacements,
        FileMode::Regular,
    )?;
    writer.copy_template(
        &spec.rust_templates.join("deny.toml"),
        &spec.root.join("deny.toml"),
        spec.replacements,
        FileMode::Regular,
    )?;

    if spec.is_monorepo {
        writer.write_rendered(
            &spec.root.join("Cargo.toml"),
            &build_root_cargo_workspace_toml(spec.rust_edition, spec.rust_version),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("moon.yml"),
            &build_api_moon_yml(spec.with_contracts),
            FileMode::Regular,
        )?;
    } else {
        writer.copy_template(
            &spec.rust_templates.join("githooks/pre-commit"),
            &spec.root.join(".githooks/pre-commit"),
            spec.replacements,
            FileMode::Executable,
        )?;
        writer.copy_template(
            &spec.rust_templates.join("githooks/pre-push"),
            &spec.root.join(".githooks/pre-push"),
            spec.replacements,
            FileMode::Executable,
        )?;
    }

    writer.write_rendered(
        &spec.rust_root.join("Cargo.toml"),
        &build_rust_crate_cargo_toml(spec),
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &spec.rust_root.join("Dockerfile"),
        &build_rust_dockerfile(
            spec.rust_version,
            spec.crate_name,
            spec.with_db,
            spec.is_monorepo,
        ),
        FileMode::Regular,
    )?;
    write_rust_sources(spec, writer)?;
    Ok(())
}

/// Writes Rust service sources for either stateless core or `--rust-db` / `--rust-cache`.
///
/// # Errors
///
/// Returns an error if reading templates or writing files fails.
pub fn write_rust_sources(spec: &RustScaffoldSpec<'_>, writer: &mut TemplateWriter) -> Result<()> {
    for (src, dest) in [
        ("src/lib.rs.tmpl", "src/lib.rs"),
        ("src/domain.rs.tmpl", "src/domain.rs"),
        ("src/domain/item.rs.tmpl", "src/domain/item.rs"),
    ] {
        writer.copy_template(
            &spec.rust_templates.join(src),
            &spec.rust_root.join(dest),
            spec.replacements,
            FileMode::Regular,
        )?;
    }
    writer.write_rendered(
        &spec.rust_root.join("src/bin/export_openapi.rs"),
        &build_export_openapi_bin(spec.crate_ident),
        FileMode::Regular,
    )?;

    if spec.with_db && spec.with_cache {
        for (src, dest) in [
            ("migrations/0001_init.sql", "migrations/0001_init.sql"),
            ("src/main.rs.tmpl", "src/main.rs"),
            ("src/config.rs.tmpl", "src/config.rs"),
            ("src/error.rs.tmpl", "src/error.rs"),
            ("src/openapi.rs.tmpl", "src/openapi.rs"),
            ("src/state.rs.tmpl", "src/state.rs"),
            ("src/routes.rs.tmpl", "src/routes.rs"),
            ("src/routes/health.rs.tmpl", "src/routes/health.rs"),
            ("src/routes/items.rs.tmpl", "src/routes/items.rs"),
            ("tests/api_postgres.rs.tmpl", "tests/api_postgres.rs"),
        ] {
            writer.copy_template(
                &spec.rust_templates.join(src),
                &spec.rust_root.join(dest),
                spec.replacements,
                FileMode::Regular,
            )?;
        }
        return Ok(());
    }

    if spec.with_db {
        for (src, dest) in [
            ("migrations/0001_init.sql", "migrations/0001_init.sql"),
            ("src/main.rs.tmpl", "src/main.rs"),
            ("src/config.rs.tmpl", "src/config.rs"),
            ("src/error.rs.tmpl", "src/error.rs"),
            ("src/openapi.rs.tmpl", "src/openapi.rs"),
            ("src/routes.rs.tmpl", "src/routes.rs"),
            ("src/routes/health.rs.tmpl", "src/routes/health.rs"),
            ("tests/api_postgres.rs.tmpl", "tests/api_postgres.rs"),
        ] {
            writer.copy_template(
                &spec.rust_templates.join(src),
                &spec.rust_root.join(dest),
                spec.replacements,
                FileMode::Regular,
            )?;
        }
        writer.write_rendered(
            &spec.rust_root.join("src/state.rs"),
            &build_rust_state_db_only(),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/routes/items.rs"),
            &build_rust_items_db_only(),
            FileMode::Regular,
        )?;
    } else {
        writer.write_rendered(
            &spec.rust_root.join("src/main.rs"),
            &build_rust_main_stateless(spec.crate_ident),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/config.rs"),
            &build_rust_config_stateless(),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/error.rs"),
            &build_rust_error_stateless(),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/state.rs"),
            &build_rust_state_stateless(spec.with_cache),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/routes.rs"),
            "//! HTTP route handlers organized as named modules (no `mod.rs`).\n\npub mod health;\n",
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/routes/health.rs"),
            &build_rust_health_stateless(),
            FileMode::Regular,
        )?;
        writer.write_rendered(
            &spec.rust_root.join("src/openapi.rs"),
            &build_rust_openapi_stateless(spec.crate_name),
            FileMode::Regular,
        )?;
    }

    Ok(())
}

/// Builds a Rust service `Cargo.toml` with only enabled crates.
#[must_use]
pub fn build_rust_crate_cargo_toml(spec: &RustScaffoldSpec<'_>) -> String {
    let baseline = spec.baseline;
    let msrv = spec
        .rust_version
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".");
    let mut deps = vec![
        format!(
            "anyhow = \"{}\"",
            crate_major_minor(baseline, "anyhow", "1")
        ),
        format!(
            "axum = {{ version = \"{}\", features = [\"macros\"] }}",
            crate_major_minor(baseline, "axum", "0.8")
        ),
        format!("bon = \"{}\"", crate_major_minor(baseline, "bon", "3")),
        format!(
            "jiff = {{ version = \"{}\", features = [\"serde\"] }}",
            crate_major_minor(baseline, "jiff", "1")
        ),
        format!(
            "secrecy = \"{}\"",
            crate_major_minor(baseline, "secrecy", "0.10")
        ),
        format!(
            "serde = {{ version = \"{}\", features = [\"derive\"] }}",
            crate_major_minor(baseline, "serde", "1")
        ),
        format!(
            "serde_json = \"{}\"",
            crate_major_minor(baseline, "serde_json", "1")
        ),
        format!(
            "thiserror = \"{}\"",
            crate_major_minor(baseline, "thiserror", "2")
        ),
        format!(
            "tokio = {{ version = \"{}\", features = [\"macros\", \"net\", \"rt-multi-thread\", \"signal\"] }}",
            crate_major_minor(baseline, "tokio", "1")
        ),
        format!(
            "tower-http = {{ version = \"{}\", features = [\"catch-panic\", \"compression-gzip\", \"cors\", \"request-id\", \"timeout\", \"trace\"] }}",
            crate_major_minor(baseline, "tower-http", "0.7")
        ),
        format!(
            "tracing = \"{}\"",
            crate_major_minor(baseline, "tracing", "0.1")
        ),
        format!(
            "tracing-subscriber = {{ version = \"{}\", features = [\"env-filter\", \"json\"] }}",
            crate_major_minor(baseline, "tracing-subscriber", "0.3")
        ),
        format!(
            "utoipa = {{ version = \"{}\", features = [\"axum_extras\", \"uuid\"] }}",
            crate_major_minor(baseline, "utoipa", "6")
        ),
        format!(
            "utoipa-axum = \"{}\"",
            crate_major_minor(baseline, "utoipa-axum", "0.3")
        ),
        format!(
            "utoipa-scalar = {{ version = \"{}\", features = [\"axum\"] }}",
            crate_major_minor(baseline, "utoipa-scalar", "0.4")
        ),
        format!(
            "uuid = {{ version = \"{}\", features = [\"serde\", \"v7\"] }}",
            crate_major_minor(baseline, "uuid", "1")
        ),
    ];

    if spec.with_db {
        deps.push(format!(
            "jiff-sqlx = {{ version = \"{}\", features = [\"postgres\"] }}",
            crate_major_minor(baseline, "jiff-sqlx", "1")
        ));
        deps.push(format!(
            "sqlx = {{ version = \"{}\", default-features = false, features = [\"runtime-tokio\", \"tls-rustls\", \"postgres\", \"migrate\", \"macros\", \"uuid\"] }}",
            crate_major_minor(baseline, "sqlx", "0.9")
        ));
    }
    if spec.with_cache {
        deps.push(format!(
            "moka = {{ version = \"{}\", features = [\"future\"] }}",
            crate_major_minor(baseline, "moka", "0.12")
        ));
    }
    deps.sort();

    let mut dev_deps = vec![
        format!(
            "http-body-util = \"{}\"",
            crate_major_minor(baseline, "http-body-util", "0.1")
        ),
        format!(
            "tower = {{ version = \"{}\", features = [\"util\"] }}",
            crate_major_minor(baseline, "tower", "0.5")
        ),
    ];
    if spec.with_db {
        dev_deps.push(format!(
            "testcontainers-modules = {{ version = \"{}\", features = [\"postgres\"] }}",
            crate_major_minor(baseline, "testcontainers-modules", "0.16")
        ));
    }
    dev_deps.sort();

    let (pkg_meta, lints) = if spec.is_monorepo {
        (
            "edition.workspace = true\nrust-version.workspace = true".to_owned(),
            "[lints]\nworkspace = true".to_owned(),
        )
    } else {
        (
            format!(
                "edition = \"{}\"\nrust-version = \"{msrv}\"",
                spec.rust_edition
            ),
            build_rust_lints_block("lints"),
        )
    };

    format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\n{pkg_meta}\npublish = false\n\n[dependencies]\n{}\n\n[dev-dependencies]\n{}\n\n{lints}\n",
        spec.crate_name,
        deps.join("\n"),
        dev_deps.join("\n")
    )
}

fn build_rust_dockerfile(
    rust_version: &str,
    crate_name: &str,
    with_db: bool,
    is_monorepo: bool,
) -> String {
    if is_monorepo {
        return format!(
            "# syntax=docker/dockerfile:1\n# Build from the monorepo root: docker build -f services/api/Dockerfile .\n\nFROM rust:{rust_version}-slim-bookworm AS builder\nWORKDIR /app\n\nCOPY Cargo.toml Cargo.lock* ./\nCOPY services/api ./services/api\n\nRUN --mount=type=cache,target=/usr/local/cargo/registry \\\n    --mount=type=cache,target=/app/target \\\n    (cargo build --release --locked -p {crate_name} --bin {crate_name} 2>/dev/null || cargo build --release -p {crate_name} --bin {crate_name}) && \\\n    cp /app/target/release/{crate_name} /usr/local/bin/app\n\nFROM gcr.io/distroless/cc-debian12:nonroot\nWORKDIR /app\nCOPY --from=builder /usr/local/bin/app /usr/local/bin/app\n\nENV PORT=8080\nEXPOSE 8080\n\nENTRYPOINT [\"/usr/local/bin/app\"]\n"
        );
    }

    let copy_migrations = if with_db {
        "COPY migrations ./migrations\n"
    } else {
        ""
    };
    format!(
        "# syntax=docker/dockerfile:1\n\nFROM rust:{rust_version}-slim-bookworm AS builder\nWORKDIR /app\n\nCOPY Cargo.toml Cargo.lock* ./\n{copy_migrations}COPY src ./src\n\nRUN --mount=type=cache,target=/usr/local/cargo/registry \\\n    --mount=type=cache,target=/app/target \\\n    (cargo build --release --locked --bin {crate_name} 2>/dev/null || cargo build --release --bin {crate_name}) && \\\n    cp /app/target/release/{crate_name} /usr/local/bin/app\n\nFROM gcr.io/distroless/cc-debian12:nonroot\nWORKDIR /app\nCOPY --from=builder /usr/local/bin/app /usr/local/bin/app\n\nENV PORT=8080\nEXPOSE 8080\n\nENTRYPOINT [\"/usr/local/bin/app\"]\n"
    )
}

fn build_rust_lints_block(prefix: &str) -> String {
    format!(
        "[{prefix}.rust]\nunsafe_code = \"forbid\"\nunsafe_op_in_unsafe_fn = \"deny\"\n\n[{prefix}.clippy]\nmod_module_files = \"deny\"\nunwrap_used = \"deny\"\ndbg_macro = \"deny\"\ntodo = \"deny\"\nprint_stdout = \"deny\"\nprint_stderr = \"deny\"\nundocumented_unsafe_blocks = \"deny\"\nmultiple_unsafe_ops_per_block = \"deny\""
    )
}

/// Renders `src/bin/export_openapi.rs` for zero-DB build-time OpenAPI export.
#[must_use]
pub fn build_export_openapi_bin(crate_ident: &str) -> String {
    format!(
        r#"//! Exports the OpenAPI JSON spec at build/test time (zero database required).

use std::fs;
use std::path::PathBuf;

use anyhow::Context;

fn main() -> anyhow::Result<()> {{
    let out_path = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("openapi.json"), PathBuf::from);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {{
        fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {{}}", parent.display()))?;
    }}
    let spec = {crate_ident}::openapi::openapi_spec();
    let json = serde_json::to_string_pretty(&spec).context("serializing OpenAPI spec")?;
    fs::write(&out_path, format!("{{json}}\n"))
        .with_context(|| format!("writing {{}}", out_path.display()))?;
    Ok(())
}}
"#
    )
}

fn build_root_cargo_workspace_toml(rust_edition: &str, rust_version: &str) -> String {
    format!(
        "[workspace]\nresolver = \"3\"\nmembers = [\"services/api\"]\n\n[workspace.package]\nedition = \"{rust_edition}\"\nrust-version = \"{rust_version}\"\n\n{}\n",
        build_rust_lints_block("workspace.lints")
    )
}

fn build_rust_main_stateless(crate_ident: &str) -> String {
    format!(
        r#"//! Application entrypoint with structured tracing and graceful shutdown.

use anyhow::Context;
use {crate_ident}::config::AppConfig;
use {crate_ident}::state::AppState;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> anyhow::Result<()> {{
    init_tracing();

    let config = AppConfig::from_env().context("loading application configuration")?;
    let addr = config.socket_addr();

    let state = AppState::builder().build();
    let app = {crate_ident}::build_router(state);

    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding TCP listener on {{addr}}"))?;

    tracing::info!(%addr, "listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("running HTTP server")?;

    Ok(())
}}

fn init_tracing() {{
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info"));

    let json_logs = std::env::var("LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false);

    if json_logs {{
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().json())
            .init();
    }} else {{
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer())
            .init();
    }}
}}

async fn shutdown_signal() {{
    let ctrl_c = async {{
        if let Err(err) = tokio::signal::ctrl_c().await {{
            tracing::error!(error = %err, "failed to install Ctrl+C handler");
        }}
    }};

    #[cfg(unix)]
    let terminate = async {{
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {{
            Ok(mut stream) => {{
                stream.recv().await;
            }}
            Err(err) => {{
                tracing::error!(error = %err, "failed to install SIGTERM handler");
            }}
        }}
    }};

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {{
        () = ctrl_c => {{}},
        () = terminate => {{}},
    }}

    tracing::info!("shutdown signal received");
}}
"#
    )
}

fn build_rust_config_stateless() -> String {
    r#"//! Application configuration parsed from environment variables.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use bon::Builder;
use thiserror::Error;

/// Default port aligned with Cloud Run's `PORT` contract.
const DEFAULT_PORT: u16 = 8080;

/// Configuration loading errors.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// An environment variable could not be parsed into the target type.
    #[error("invalid environment variable `{name}`: {reason}")]
    Invalid {
        /// Environment variable name.
        name: &'static str,
        /// Parse failure detail.
        reason: String,
    },
}

/// Runtime configuration for the service.
#[derive(Debug, Clone, Builder)]
pub struct AppConfig {
    /// Interface to bind the HTTP listener to.
    #[builder(default = IpAddr::V4(Ipv4Addr::UNSPECIFIED))]
    pub host: IpAddr,

    /// Port to bind the HTTP listener to.
    #[builder(default = DEFAULT_PORT)]
    pub port: u16,
}

impl AppConfig {
    /// Loads and validates configuration from process environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when an environment variable is malformed.
    pub fn from_env() -> Result<Self, ConfigError> {
        let port = match std::env::var("PORT") {
            Ok(raw) => raw.parse::<u16>().map_err(|err| ConfigError::Invalid {
                name: "PORT",
                reason: err.to_string(),
            })?,
            Err(_) => DEFAULT_PORT,
        };

        Ok(Self::builder().port(port).build())
    }

    /// Returns the resolved [`SocketAddr`] for the HTTP server.
    #[must_use]
    pub const fn socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_applies_cloud_run_defaults() {
        let cfg = AppConfig::builder().build();
        assert_eq!(cfg.port, 8080);
        assert_eq!(cfg.socket_addr(), SocketAddr::from(([0, 0, 0, 0], 8080)));
    }
}
"#
    .to_owned()
}

fn build_rust_error_stateless() -> String {
    r#"//! Typed application errors mapped to HTTP Problem Details responses.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

/// RFC 9457-style error response payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    /// Machine-readable error code.
    pub code: &'static str,
    /// Human-readable error summary.
    pub message: String,
}

/// Application error type for HTTP handlers and domain operations.
#[derive(Debug, Error)]
pub enum AppError {
    /// Input validation failure (HTTP 400).
    #[error("{0}")]
    Validation(String),

    /// Requested resource was not found (HTTP 404).
    #[error("{0}")]
    NotFound(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Validation(msg) => (StatusCode::BAD_REQUEST, "VALIDATION_ERROR", msg),
            Self::NotFound(msg) => (StatusCode::NOT_FOUND, "NOT_FOUND", msg),
        };

        (status, Json(ErrorResponse { code, message })).into_response()
    }
}
"#
    .to_owned()
}

fn build_rust_state_stateless(with_cache: bool) -> String {
    if with_cache {
        r#"//! Shared application state holding a `moka` async in-memory cache.

use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use uuid::Uuid;

use crate::domain::item::Item;

const DEFAULT_CACHE_CAPACITY: u64 = 10_000;
const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(60);

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

#[derive(Debug)]
struct AppStateInner {
    item_cache: Cache<Uuid, Item>,
}

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`] with a `moka` async cache.
    #[builder]
    #[must_use]
    pub fn new(
        #[builder(default = DEFAULT_CACHE_CAPACITY)] cache_capacity: u64,
        #[builder(default = DEFAULT_CACHE_TTL)] cache_ttl: Duration,
    ) -> Self {
        let item_cache = Cache::builder()
            .max_capacity(cache_capacity)
            .time_to_live(cache_ttl)
            .build();
        Self {
            inner: Arc::new(AppStateInner { item_cache }),
        }
    }

    /// Returns a reference to the `moka` async item cache.
    #[must_use]
    pub fn item_cache(&self) -> &Cache<Uuid, Item> {
        &self.inner.item_cache
    }
}
"#
        .to_owned()
    } else {
        r#"//! Shared application state passed to Axum handlers.

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone, Default)]
pub struct AppState;

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`].
    #[builder]
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}
"#
        .to_owned()
    }
}

fn build_rust_state_db_only() -> String {
    r#"//! Shared application state holding the PostgreSQL connection pool.

use std::sync::Arc;

use sqlx::PgPool;

/// Cheaply cloneable application state passed to Axum handlers.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

#[derive(Debug)]
struct AppStateInner {
    db: PgPool,
}

#[bon::bon]
impl AppState {
    /// Constructs [`AppState`] with a PostgreSQL pool.
    #[builder]
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self {
            inner: Arc::new(AppStateInner { db }),
        }
    }

    /// Returns a reference to the PostgreSQL connection pool.
    #[must_use]
    pub fn db(&self) -> &PgPool {
        &self.inner.db
    }
}
"#
    .to_owned()
}

fn build_rust_items_db_only() -> String {
    r#"//! Example CRUD handlers demonstrating `sqlx`, `jiff_sqlx`, `bon`, and `utoipa`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use jiff_sqlx::ToSqlx;
use sqlx::FromRow;
use uuid::Uuid;

use crate::domain::item::{CreateItemRequest, Item};
use crate::error::{AppError, ErrorResponse};
use crate::state::AppState;

#[derive(Debug, FromRow)]
struct ItemRow {
    id: Uuid,
    title: String,
    created_at: jiff_sqlx::Timestamp,
}

impl From<ItemRow> for Item {
    fn from(row: ItemRow) -> Self {
        Self::builder()
            .id(row.id)
            .title(row.title)
            .created_at(row.created_at.to_jiff())
            .build()
    }
}

/// Creates a new item in PostgreSQL (`POST /v1/items`).
#[utoipa::path(
    post,
    path = "/v1/items",
    tag = "items",
    request_body = CreateItemRequest,
    responses(
        (status = 201, description = "Item created", body = Item),
        (status = 400, description = "Validation error", body = ErrorResponse)
    )
)]
pub async fn create_item(
    State(state): State<AppState>,
    Json(payload): Json<CreateItemRequest>,
) -> Result<(StatusCode, Json<Item>), AppError> {
    let title = payload.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(AppError::Validation(
            "title must be between 1 and 200 characters".to_owned(),
        ));
    }

    let item = Item::builder().title(title).build();

    sqlx::query("INSERT INTO items (id, title, created_at) VALUES ($1, $2, $3)")
        .bind(item.id)
        .bind(&item.title)
        .bind(item.created_at.to_sqlx())
        .execute(state.db())
        .await?;

    Ok((StatusCode::CREATED, Json(item)))
}

/// Lists up to 50 recent items (`GET /v1/items`).
#[utoipa::path(
    get,
    path = "/v1/items",
    tag = "items",
    responses(
        (status = 200, description = "Recent items", body = [Item])
    )
)]
pub async fn list_items(State(state): State<AppState>) -> Result<Json<Vec<Item>>, AppError> {
    let rows = sqlx::query_as::<_, ItemRow>(
        "SELECT id, title, created_at FROM items ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(state.db())
    .await?;

    let items = rows.into_iter().map(Item::from).collect();
    Ok(Json(items))
}

/// Fetches a single item by ID (`GET /v1/items/{id}`).
#[utoipa::path(
    get,
    path = "/v1/items/{id}",
    tag = "items",
    params(
        ("id" = Uuid, Path, description = "Item UUID")
    ),
    responses(
        (status = 200, description = "Item found", body = Item),
        (status = 404, description = "Item not found", body = ErrorResponse)
    )
)]
pub async fn get_item(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Item>, AppError> {
    let row = sqlx::query_as::<_, ItemRow>("SELECT id, title, created_at FROM items WHERE id = $1")
        .bind(id)
        .fetch_optional(state.db())
        .await?
        .ok_or_else(|| AppError::NotFound(format!("item {id} not found")))?;

    Ok(Json(Item::from(row)))
}
"#
    .to_owned()
}

fn build_rust_health_stateless() -> String {
    r#"//! Liveness and readiness endpoints (`/livez`, `/readyz`).

use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

/// Health probe response body.
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Service status indicator (`ok`).
    pub status: &'static str,
}

/// Liveness probe (`GET /livez`).
#[utoipa::path(
    get,
    path = "/livez",
    tag = "health",
    responses(
        (status = 200, description = "Process is alive", body = HealthResponse)
    )
)]
pub async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// Readiness probe (`GET /readyz`).
#[utoipa::path(
    get,
    path = "/readyz",
    tag = "health",
    responses(
        (status = 200, description = "Service is ready", body = HealthResponse)
    )
)]
pub async fn readiness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}
"#
    .to_owned()
}

fn build_rust_openapi_stateless(crate_name: &str) -> String {
    format!(
        r#"//! OpenAPI assembly (`utoipa` + `utoipa-axum` + `utoipa-scalar`).

use axum::Router;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{{Scalar, Servable}};

use crate::routes::health;
use crate::state::AppState;

/// Root OpenAPI specification assembled from registered Axum routes.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "{crate_name} API",
        version = "0.1.0"
    ),
    tags(
        (name = "health", description = "Liveness and readiness probes")
    )
)]
pub struct ApiDoc;

/// Builds the Axum router and OpenAPI spec without requiring runtime state or a database connection.
pub fn openapi_router() -> (Router<AppState>, utoipa::openapi::OpenApi) {{
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::liveness))
        .routes(routes!(health::readiness))
        .split_for_parts()
}}

/// Returns the assembled OpenAPI specification with zero database or network access.
#[must_use]
pub fn openapi_spec() -> utoipa::openapi::OpenApi {{
    openapi_router().1
}}

/// Builds the Axum router with automatic OpenAPI registration and Scalar UI at `/docs`.
pub fn router(state: AppState) -> Router {{
    let (router, api) = openapi_router();
    let router = router.with_state(state);

    let openapi_json = api.clone();
    router
        .route(
            "/api-docs/openapi.json",
            axum::routing::get(move || {{
                let spec = openapi_json.clone();
                async move {{ axum::Json(spec) }}
            }}),
        )
        .merge(Scalar::with_url("/docs", api))
}}
"#
    )
}
