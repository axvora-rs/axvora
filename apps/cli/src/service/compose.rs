//! Docker Compose service fragments for local development providers.
//!
//! Modeled on Laravel Sail's per-service compose stubs (MIT): one named
//! image with an env-forwarded host port, a named volume, a healthcheck,
//! and the shared `axvora` network. Secrets have no defaults — database
//! and S3 credentials must come from the environment (`${VAR:?…}` fails
//! fast) instead of shipping a usable password in generated files.

use std::path::Path;

use super::super::file_ops::write_new_file;
use super::super::output::{Signal, human_status, stdout_text};

/// Canonical local-development services and their accepted aliases.
const SERVICES: [(&str, &str, &str); 5] = [
    ("postgres", "pgsql", POSTGRES),
    ("mysql", "mysql", MYSQL),
    ("redis", "redis", REDIS),
    ("mailpit", "mailpit", MAILPIT),
    ("rustfs", "s3", RUSTFS),
];

const POSTGRES: &str = "\
    postgres:
        image: 'postgres:18-alpine'
        ports:
            - '${FORWARD_POSTGRES_PORT:-5432}:5432'
        environment:
            POSTGRES_DB: '${AXVORA_DB_DATABASE:-axvora}'
            POSTGRES_USER: '${AXVORA_DB_USERNAME:-axvora}'
            POSTGRES_PASSWORD: '${AXVORA_DB_PASSWORD:?AXVORA_DB_PASSWORD must be set}'
        volumes:
            - 'axvora-postgres:/var/lib/postgresql'
        networks:
            - axvora
        healthcheck:
            test: [\"CMD\", \"pg_isready\", \"-q\", \"-d\", \"${AXVORA_DB_DATABASE:-axvora}\", \"-U\", \"${AXVORA_DB_USERNAME:-axvora}\"]
            retries: 3
            timeout: 5s
";

const MYSQL: &str = "\
    mysql:
        image: 'mysql:8.4'
        ports:
            - '${FORWARD_MYSQL_PORT:-3306}:3306'
        environment:
            MYSQL_ROOT_PASSWORD: '${AXVORA_DB_PASSWORD:?AXVORA_DB_PASSWORD must be set}'
            MYSQL_DATABASE: '${AXVORA_DB_DATABASE:-axvora}'
            MYSQL_USER: '${AXVORA_DB_USERNAME:-axvora}'
            MYSQL_PASSWORD: '${AXVORA_DB_PASSWORD:?AXVORA_DB_PASSWORD must be set}'
        volumes:
            - 'axvora-mysql:/var/lib/mysql'
        networks:
            - axvora
        healthcheck:
            test: [\"CMD\", \"mysqladmin\", \"ping\", \"-p${AXVORA_DB_PASSWORD}\"]
            retries: 3
            timeout: 5s
";

const REDIS: &str = "\
    redis:
        image: 'redis:alpine'
        ports:
            - '${FORWARD_REDIS_PORT:-6379}:6379'
        volumes:
            - 'axvora-redis:/data'
        networks:
            - axvora
        healthcheck:
            test: [\"CMD\", \"redis-cli\", \"ping\"]
            retries: 3
            timeout: 5s
";

const MAILPIT: &str = "\
    mailpit:
        image: 'axllent/mailpit:latest'
        ports:
            - '${FORWARD_MAILPIT_PORT:-1025}:1025'
            - '${FORWARD_MAILPIT_DASHBOARD_PORT:-8025}:8025'
        networks:
            - axvora
";

const RUSTFS: &str = "\
    rustfs:
        image: 'rustfs/rustfs:latest'
        ports:
            - '${FORWARD_RUSTFS_PORT:-9000}:9000'
            - '${FORWARD_RUSTFS_CONSOLE_PORT:-9001}:9001'
        environment:
            RUSTFS_VOLUMES: '/data'
            RUSTFS_ADDRESS: '0.0.0.0:9000'
            RUSTFS_CONSOLE_ADDRESS: '0.0.0.0:9001'
            RUSTFS_CONSOLE_ENABLE: 'true'
            RUSTFS_ACCESS_KEY: '${AXVORA_S3_ACCESS_KEY:?AXVORA_S3_ACCESS_KEY must be set}'
            RUSTFS_SECRET_KEY: '${AXVORA_S3_SECRET_KEY:?AXVORA_S3_SECRET_KEY must be set}'
        volumes:
            - 'axvora-rustfs:/data'
        networks:
            - axvora
        healthcheck:
            test: [\"CMD\", \"sh\", \"-c\", \"curl -f http://127.0.0.1:9000/health && curl -f http://127.0.0.1:9001/health\"]
            interval: 30s
            timeout: 10s
            retries: 3
            start_period: 40s
";

fn resolve(name: &str) -> Result<(&'static str, &'static str), String> {
    let wanted = name.trim().to_ascii_lowercase();
    for (canonical, alias, fragment) in SERVICES {
        if wanted == canonical || wanted == alias || (canonical == "rustfs" && wanted == "minio") {
            return Ok((canonical, fragment));
        }
    }
    Err(format!(
        "unknown compose service `{name}`; supported: postgres (pgsql), mysql, redis, mailpit, rustfs (s3, minio)"
    ))
}

/// The application service rendered into a deployment topology.
pub(crate) struct AppService<'a> {
    pub name: &'a str,
    pub dockerfile: &'a str,
    pub port: u16,
}

struct Sections {
    fragments: String,
    volumes: String,
    names: Vec<&'static str>,
}

fn sections(requested: &[String]) -> Result<Sections, String> {
    let mut seen = Vec::<&'static str>::new();
    let mut fragments = String::new();
    let mut volumes = String::new();
    for name in requested {
        let (canonical, fragment) = resolve(name)?;
        if seen.contains(&canonical) {
            continue;
        }
        seen.push(canonical);
        // Fragments open with an unindented service name (line-continuation
        // in the literal); the body is already indented for compose.
        fragments.push_str("    ");
        fragments.push_str(fragment);
        if canonical != "mailpit" {
            volumes.push_str(&format!("    axvora-{canonical}:\n"));
        }
    }
    Ok(Sections {
        fragments,
        volumes,
        names: seen,
    })
}

/// Renders a deterministic compose document for the requested services,
/// preserving request order and dropping duplicates.
pub fn compose_document(requested: &[String]) -> Result<String, String> {
    if requested.is_empty() {
        return Err(
            "at least one compose service is required (postgres, mysql, redis, mailpit, rustfs)"
                .to_owned(),
        );
    }
    let sections = sections(requested)?;
    let mut document = String::from(
        "# Generated by `axvora service compose`. Secrets come from the\n\
         # environment; no usable defaults are embedded.\n\
         name: axvora\n\nservices:\n",
    );
    document.push_str(&sections.fragments);
    document.push_str("\nnetworks:\n    axvora:\n");
    if !sections.volumes.is_empty() {
        document.push_str("\nvolumes:\n");
        document.push_str(&sections.volumes);
    }
    Ok(document)
}

/// Renders a deployment topology with the application service first and the
/// requested dependency services next to it. The application service depends
/// on every included dependency.
pub(crate) fn compose_topology(
    requested: &[String],
    app: AppService<'_>,
) -> Result<String, String> {
    let sections = sections(requested)?;
    let mut document = String::from(
        "# Generated by `axvora deploy compose`. Secrets come from the\n\
         # environment; no usable defaults are embedded.\n\
         name: axvora\n\nservices:\n",
    );
    document.push_str(&format!(
        "    {name}:\n        build:\n            context: .\n            dockerfile: {dockerfile}\n        ports:\n            - '{port}:{port}'\n        environment:\n            AXVORA_LISTEN_ADDR: '0.0.0.0:{port}'\n        networks:\n            - axvora\n",
        name = app.name,
        dockerfile = app.dockerfile,
        port = app.port,
    ));
    if !sections.names.is_empty() {
        document.push_str("        depends_on:\n");
        for name in &sections.names {
            document.push_str(&format!("            - {name}\n"));
        }
    }
    document.push_str(&sections.fragments);
    document.push_str("\nnetworks:\n    axvora:\n");
    if !sections.volumes.is_empty() {
        document.push_str("\nvolumes:\n");
        document.push_str(&sections.volumes);
    }
    Ok(document)
}

/// Prints the compose document, or writes it to a new file when an output
/// path is given (existing files are never overwritten).
pub fn compose(requested: &[String], output: Option<&Path>) -> Result<(), String> {
    let document = compose_document(requested)?;
    if let Some(output) = output {
        write_new_file(output, &document)
            .map_err(|error| format!("failed to create {}: {error}", output.display()))?;
        human_status(
            Signal::Success,
            &format!("Wrote compose services to {}", output.display()),
        );
        Ok(())
    } else {
        stdout_text(&document)
    }
}

#[cfg(test)]
mod tests {
    use super::{AppService, compose_document, compose_topology};

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn renders_requested_services_in_order_without_duplicates() {
        let document = compose_document(&names(&["redis", "pgsql", "redis"]))
            .unwrap_or_else(|error| panic!("{error}"));
        let redis_at = document
            .find("\n    redis:")
            .unwrap_or_else(|| panic!("{document}"));
        let postgres_at = document
            .find("\n    postgres:")
            .unwrap_or_else(|| panic!("{document}"));
        assert!(redis_at < postgres_at, "request order must be preserved");
        assert_eq!(document.matches("redis:alpine").count(), 1);
        assert!(document.contains("axvora-postgres:"));
        assert!(document.contains("axvora-redis:"));
        assert!(!document.contains("axvora-mailpit:"));
    }

    #[test]
    fn secrets_have_no_defaults_and_healthchecks_present() {
        let document = compose_document(&names(&["postgres", "mysql", "s3"]))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(document.contains("AXVORA_DB_PASSWORD:?"));
        assert!(document.contains("AXVORA_S3_SECRET_KEY:?"));
        assert!(!document.contains(":-secret"));
        assert!(document.contains("pg_isready"));
        assert!(document.contains("mysqladmin"));
        assert!(document.contains("127.0.0.1:9000/health"));
    }

    #[test]
    fn topology_adds_the_application_before_dependencies() {
        let document = compose_topology(
            &names(&["postgres", "redis", "postgres"]),
            AppService {
                name: "app",
                dockerfile: "Dockerfile",
                port: 8080,
            },
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let app_at = document
            .find("\n    app:")
            .unwrap_or_else(|| panic!("{document}"));
        let postgres_at = document
            .find("\n    postgres:")
            .unwrap_or_else(|| panic!("{document}"));
        assert!(app_at < postgres_at);
        assert_eq!(document.matches("postgres:18-alpine").count(), 1);
        assert!(document.contains("depends_on:\n            - postgres\n            - redis\n"));
        assert!(document.contains("dockerfile: Dockerfile"));
    }

    #[test]
    fn topology_without_dependencies_omits_depends_on() {
        let document = compose_topology(
            &[],
            AppService {
                name: "app",
                dockerfile: "Dockerfile",
                port: 3000,
            },
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert!(!document.contains("depends_on:"));
        assert!(document.contains("\nnetworks:\n    axvora:\n"));
    }

    #[test]
    fn unknown_and_empty_services_are_refused() {
        assert!(compose_document(&[]).is_err());
        match compose_document(&names(&["kafka"])) {
            Err(error) => assert!(error.contains("supported:")),
            Ok(document) => panic!("unknown service must fail, got: {document}"),
        }
    }
}
