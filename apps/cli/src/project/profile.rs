use std::{fs, path::Path};

/// Use the same peer declarations as the selected local runtime, without overriding Cargo sources.
pub(super) fn dependencies(
    facade: &str,
    runtime: Option<&Path>,
    sqlite: bool,
) -> Result<String, String> {
    let mut result = if let Some(root) = runtime {
        let root = root.canonicalize().map_err(|e| format!("runtime: {e}"))?;
        let source = fs::read_to_string(root.join("Cargo.toml")).map_err(|e| e.to_string())?;
        let manifest: toml::Value =
            toml::from_str(&source).map_err(|e| format!("runtime manifest: {e}"))?;
        let deps = manifest
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .ok_or("missing runtime workspace dependencies")?;
        let mut lines = Vec::new();
        for name in ["axvora-host", "axvora-observability"] {
            let path = root.join("crates").join(name);
            if !path.join("Cargo.toml").is_file() {
                return Err(format!("missing {name}"));
            }
            let path = path.to_str().ok_or("runtime path must be UTF-8")?;
            lines.push(format!(
                "{name} = {{ path = {}, features = [\"request-debug\"] }}",
                toml::Value::String(path.into())
            ));
        }
        for name in ["axum", "axvora-core", "axvora-db"] {
            if name == "axvora-db" && !sqlite {
                continue;
            }
            let mut dependency = deps
                .get(name)
                .ok_or_else(|| format!("missing runtime dependency {name}"))?
                .clone();
            if name == "axvora-db" {
                dependency
                    .as_table_mut()
                    .ok_or("expected database peer table")?
                    .insert(
                        "features".into(),
                        toml::Value::Array(vec!["sqlite".into(), "migrations".into()]),
                    );
            }
            lines.push(format!("{name} = {dependency}"));
        }
        lines.join("\n")
    } else {
        let features = if sqlite {
            ", features = [\"sqlite-migrations\"]"
        } else {
            ""
        };
        format!("axvora = {{ path = {facade}{features} }}")
    };
    if sqlite {
        result.push_str("\nsqlx = { version = \"0.9.1\", default-features = false, features = [\"sqlite\", \"runtime-tokio\"] }\ntempfile = \"3\"");
    }
    Ok(result)
}

pub(super) const TEST_DATABASE: &str = r#"
/// Exercise the service lifecycle with a fresh database. Never use a configured URL.
pub async fn start_test() -> Result<(RunningAxvora, tempfile::TempDir), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let filename = dir.path().join("test.db");
    let url = format!("sqlite://{}?mode=rwc", filename.to_str().ok_or("invalid test path")?);
    let mut config = ApplicationConfig::parse(include_str!("../axvora.toml"))?;
    if config.databases.len() != 1 || !config.remote_services.is_empty() {
        return Err("isolated tests require one local database and no remote services".into());
    }
    config.environment = "test".into();
    config.databases[0].url = url.clone();
    // Host configuration integrity digests were removed from the published 0.2.1
    // host API (runtime tip 31da0f73). Isolated tests may mutate environment and
    // database URL directly; do not call a reseal helper that is not on the
    // published ApplicationConfig surface.
    let pool = sqlx::SqlitePool::connect(&url).await?;
    database::sqlite::run_migrations(&pool, std::path::Path::new("migrations")).await?;
    pool.close().await;
    Ok((compose(config)?.start().await?, dir))
}
"#;
