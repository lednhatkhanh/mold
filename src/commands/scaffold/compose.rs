//! Opt-in local development `compose.yaml` scaffolding (Postgres + optional Valkey).

use std::path::Path;

use anyhow::Result;

use super::templates::{FileMode, TemplateWriter};

/// Scaffolds `compose.yaml` and `.env.example` aligned with global `docker-compose-patterns`.
///
/// # Errors
///
/// Returns an error if writing `compose.yaml` or `.env.example` fails.
pub fn scaffold_compose(
    root: &Path,
    project_name: &str,
    with_redis: bool,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let db_name = project_name.replace('-', "_");
    writer.write_rendered(
        &root.join("compose.yaml"),
        &build_compose_yaml(&db_name, with_redis),
        FileMode::Regular,
    )?;
    writer.write_rendered(
        &root.join(".env.example"),
        &build_env_example(&db_name, with_redis),
        FileMode::Regular,
    )?;
    Ok(())
}

/// Renders a canonical Docker Compose v2 `compose.yaml` with pinned tags & healthchecks.
#[must_use]
pub fn build_compose_yaml(db_name: &str, with_redis: bool) -> String {
    let mut services = vec![format!(
        r#"  db:
    image: postgres:17-alpine
    restart: unless-stopped
    environment:
      POSTGRES_USER: ${{POSTGRES_USER:-app}}
      POSTGRES_PASSWORD: ${{POSTGRES_PASSWORD:-postgres}}
      POSTGRES_DB: ${{POSTGRES_DB:-{db_name}}}
    ports:
      - "127.0.0.1:${{POSTGRES_PORT:-5432}}:5432"
    volumes:
      - pgdata:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U $${{POSTGRES_USER:-app}} -d $${{POSTGRES_DB:-{db_name}}}"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 10s"#
    )];

    let mut volumes = vec!["  pgdata:".to_owned()];

    if with_redis {
        services.push(
            r#"  cache:
    image: valkey/valkey:8-alpine
    restart: unless-stopped
    ports:
      - "127.0.0.1:${REDIS_PORT:-6379}:6379"
    volumes:
      - valkeydata:/data
    healthcheck:
      test: ["CMD", "valkey-cli", "ping"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 10s"#
                .to_owned(),
        );
        volumes.push("  valkeydata:".to_owned());
    }

    format!(
        "services:\n{}\n\nvolumes:\n{}\n",
        services.join("\n\n"),
        volumes.join("\n")
    )
}

/// Renders a matching `.env.example` for local Compose development.
#[must_use]
pub fn build_env_example(db_name: &str, with_redis: bool) -> String {
    let mut lines = vec![
        "# Local development services (matches compose.yaml)".to_owned(),
        "POSTGRES_USER=app".to_owned(),
        "POSTGRES_PASSWORD=postgres".to_owned(),
        format!("POSTGRES_DB={db_name}"),
        "POSTGRES_PORT=5432".to_owned(),
        format!("DATABASE_URL=postgres://app:postgres@127.0.0.1:5432/{db_name}"),
    ];
    if with_redis {
        lines.push("REDIS_PORT=6379".to_owned());
        lines.push("REDIS_URL=redis://127.0.0.1:6379".to_owned());
    }
    format!("{}\n", lines.join("\n"))
}
