//! Opt-in local development `compose.yaml` scaffolding (Postgres + optional Valkey).

use std::fs;
use std::path::Path;

use anyhow::Result;

use super::templates::{FileMode, TemplateWriter};

const VALKEY_SERVICE_BLOCK: &str = r#"  cache:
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
      start_period: 10s"#;

/// Scaffolds `compose.yaml` and `.env.example` aligned with global `docker-compose-patterns`.
///
/// When `with_redis` is `true` and `compose.yaml` / `.env.example` already exist without
/// Valkey/Redis, non-destructively splices the `cache` service, `valkeydata:` volume, and
/// `REDIS_*` entries without overwriting custom user configuration.
///
/// # Errors
///
/// Returns an error if reading or writing `compose.yaml` or `.env.example` fails.
pub fn scaffold_compose(
    root: &Path,
    project_name: &str,
    with_redis: bool,
    writer: &mut TemplateWriter,
) -> Result<()> {
    let db_name = project_name.replace('-', "_");
    let compose_path = root.join("compose.yaml");
    let env_path = root.join(".env.example");

    if with_redis && compose_path.is_file() {
        let existing = fs::read_to_string(&compose_path)?;
        if !existing.contains("valkey") && !existing.contains("\n  cache:") {
            let upgraded = append_valkey_to_compose(&existing);
            writer.write_rendered_force(&compose_path, &upgraded, FileMode::Regular)?;
        }
    } else {
        writer.write_rendered(
            &compose_path,
            &build_compose_yaml(&db_name, with_redis),
            FileMode::Regular,
        )?;
    }

    if with_redis && env_path.is_file() {
        let mut existing = fs::read_to_string(&env_path)?;
        if !existing.contains("REDIS_URL=") {
            if !existing.ends_with('\n') {
                existing.push('\n');
            }
            if !existing.contains("REDIS_PORT=") {
                existing.push_str("REDIS_PORT=6379\n");
            }
            existing.push_str("REDIS_URL=redis://127.0.0.1:6379\n");
            writer.write_rendered_force(&env_path, &existing, FileMode::Regular)?;
        }
    } else {
        writer.write_rendered(
            &env_path,
            &build_env_example(&db_name, with_redis),
            FileMode::Regular,
        )?;
    }
    Ok(())
}

fn append_valkey_to_compose(existing: &str) -> String {
    let mut out = if let Some(idx) = existing.find("\nvolumes:") {
        let before = existing[..idx].trim_end_matches('\n');
        let after = &existing[idx..];
        format!("{before}\n\n{VALKEY_SERVICE_BLOCK}\n{after}")
    } else {
        let trimmed = existing.trim_end_matches('\n');
        format!("{trimmed}\n\n{VALKEY_SERVICE_BLOCK}\n\nvolumes:\n")
    };

    if !out.contains("valkeydata:") {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("  valkeydata:\n");
    }
    out
}

/// Renders a canonical Docker Compose v2 `compose.yaml` with pinned tags & healthchecks.
#[must_use]
pub fn build_compose_yaml(db_name: &str, with_redis: bool) -> String {
    let pg_check = format!(
        "[\"CMD-SHELL\", \"pg_isready -U $${{POSTGRES_USER:-app}} -d $${{POSTGRES_DB:-{db_name}}}\"]"
    );
    let pg_test = if 12 + pg_check.len() > 100 {
        format!("      test:\n        {pg_check}")
    } else {
        format!("      test: {pg_check}")
    };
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
{pg_test}
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 10s"#
    )];

    let mut volumes = vec!["  pgdata:".to_owned()];

    if with_redis {
        services.push(VALKEY_SERVICE_BLOCK.to_owned());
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
