use std::path::PathBuf;

use axvora_db::{DatabaseConfig, DatabaseId, ProviderRegistry};

use super::{
    cli::{DatabaseCommand, MigrationCommand},
    config::load_application_config,
    output::{Signal, human_line, human_status},
};

mod migration_files;
mod migration_runtime;
mod migrations;
#[cfg(any(feature = "postgres", feature = "mysql"))]
mod relational;
mod rows;
mod schema;
#[cfg(feature = "sqlite")]
mod snapshot;

pub(super) use migration_files::create_migration_files;
#[cfg(all(feature = "migrations", test))]
pub(super) use migrations::plan_migration_rollback;

pub(super) async fn execute_database(command: DatabaseCommand) -> Result<(), String> {
    match command {
        DatabaseCommand::List { file } => execute_list(file),
        DatabaseCommand::Inspect { name, file } => execute_inspect(name, file),
        DatabaseCommand::Schema { name, file, json } => schema::execute(name, file, json).await,
        DatabaseCommand::Rows {
            name,
            table,
            filter,
            limit,
            offset,
            file,
            json,
        } => rows::execute(name, table, limit, offset, file, json, filter).await,
        #[cfg(feature = "sqlite")]
        DatabaseCommand::Snapshot {
            name,
            directory,
            file,
            confirm,
        } => snapshot::execute(name, directory, file, confirm).await,
        DatabaseCommand::Health { name, file } => execute_health(name, file).await,
        DatabaseCommand::Migrate {
            service,
            database,
            file,
            directory,
        } => execute_migrate(service, database, file, directory).await,
        DatabaseCommand::Migration { command } => execute_migration(command).await,
    }
}

fn execute_list(file: PathBuf) -> Result<(), String> {
    let config = load_application_config(&file)?;
    if config.databases.is_empty() {
        human_line("No databases configured");
    }
    for database in config.databases {
        let provider = database
            .provider_id()
            .map_err(|error| format!("database `{}`: {error}", database.id))?;
        human_line(&format!("  {}  {}", database.id, provider));
    }
    Ok(())
}

fn execute_inspect(name: String, file: PathBuf) -> Result<(), String> {
    let config = load_application_config(&file)?;
    let database = find_database(config.databases, &name)?;
    for line in database_inspection(&database) {
        human_line(&line);
    }
    Ok(())
}

async fn execute_health(name: Option<String>, file: PathBuf) -> Result<(), String> {
    let config = load_application_config(&file)?;
    let databases = match name {
        Some(name) => vec![find_database(config.databases, &name)?],
        None => config.databases,
    };
    if databases.is_empty() {
        human_line("No databases configured");
        return Ok(());
    }
    let registry = provider_registry()?;
    for database in databases {
        let provider_id = database.provider_id().map_err(|error| error.to_string())?;
        if !registry.provider_ids().any(|id| id == provider_id) {
            return Err(format!(
                "database `{}` uses provider `{provider_id}`, which is not enabled in this CLI build",
                database.id
            ));
        }
        let engine = registry
            .connect(&database)
            .await
            .map_err(|_| database_connection_error(&database))?;
        let health = engine.health_check().await;
        engine.shutdown().await;
        health
            .map_err(|error| format!("database `{}` health check failed: {error}", database.id))?;
        human_status(
            Signal::Success,
            &format!("Database `{}` healthy.", database.id),
        );
    }
    Ok(())
}

async fn execute_migrate(
    service: String,
    database: Option<String>,
    file: PathBuf,
    directory: Option<PathBuf>,
) -> Result<(), String> {
    let config = load_application_config(&file)?;
    require_development(&file, &config.environment)?;
    let service_settings = config
        .services
        .get(&service)
        .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
    if !service_settings.enabled {
        return Err(format!(
            "service `{service}` is disabled in the application"
        ));
    }
    let database_names = match database {
        Some(database) if service_settings.databases.contains(&database) => vec![database],
        Some(database) => {
            return Err(format!(
                "service `{service}` does not declare database `{database}"
            ));
        }
        None if service_settings.databases.len() == 1 => service_settings.databases.clone(),
        None if service_settings.databases.is_empty() => {
            return Err(format!("service `{service}` declares no databases"));
        }
        None => {
            return Err(format!(
                "service `{service}` declares multiple databases; select one with `--database`"
            ));
        }
    };
    let source =
        directory.unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
    if !source.is_dir() {
        return Err(format!(
            "migration directory `{}` was not found",
            source.display()
        ));
    }
    let registry = provider_registry()?;
    for name in database_names {
        let database = find_database(config.databases.clone(), &name)?;
        let engine = registry
            .connect(&database)
            .await
            .map_err(|_| database_connection_error(&database))?;
        let result = migration_runtime::run_database_migrations(engine.as_ref(), &source).await;
        engine.shutdown().await;
        result?;
        human_status(
            Signal::Success,
            &format!("Service `{service}` migrations applied to `{name}`."),
        );
    }
    Ok(())
}

async fn execute_migration(command: MigrationCommand) -> Result<(), String> {
    match command {
        MigrationCommand::Create {
            name,
            simple,
            service,
            file,
            directory,
        } => execute_migration_create(name, simple, service, file, directory),
        MigrationCommand::Status {
            service,
            database,
            file,
            directory,
        } => migrations::execute_migration_view(service, database, file, directory, false).await,
        MigrationCommand::Plan {
            service,
            database,
            file,
            directory,
        } => migrations::execute_migration_view(service, database, file, directory, true).await,
        MigrationCommand::Rollback {
            service,
            to,
            database,
            confirm,
            file,
            directory,
        } => {
            migrations::execute_migration_rollback(service, database, to, confirm, file, directory)
                .await
        }
    }
}

fn execute_migration_create(
    name: String,
    simple: bool,
    service: String,
    file: PathBuf,
    directory: Option<PathBuf>,
) -> Result<(), String> {
    let config = load_application_config(&file)?;
    let settings = config
        .services
        .get(&service)
        .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
    if !settings.enabled {
        return Err(format!(
            "service `{service}` is disabled in the application"
        ));
    }
    let directory =
        directory.unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
    for path in create_migration_files(&name, &directory, !simple)? {
        human_status(
            Signal::Success,
            &format!("Created migration {}", path.display()),
        );
    }
    Ok(())
}

pub(super) fn database_inspection(database: &DatabaseConfig) -> [String; 5] {
    [
        format!("name: {}", database.id),
        format!("provider: {}", database.provider_id().unwrap_or("unknown")),
        format!("max_connections: {}", database.max_connections),
        format!(
            "acquire_timeout_seconds: {}",
            database.acquire_timeout_seconds
        ),
        format!("tls_mode: {:?}", database.tls_mode),
    ]
}

pub(super) fn database_connection_error(database: &DatabaseConfig) -> String {
    let provider = database.provider_id().unwrap_or("unknown");
    format!(
        "database `{}` connection failed ({provider}); check its URL or environment reference, credentials, enabled CLI provider feature, and server reachability",
        database.id
    )
}

pub(super) fn find_database(
    databases: Vec<DatabaseConfig>,
    name: &str,
) -> Result<DatabaseConfig, String> {
    let id =
        DatabaseId::new(name.to_owned()).map_err(|_| format!("invalid database name `{name}`"))?;
    databases
        .into_iter()
        .find(|database| database.id == id)
        .ok_or_else(|| format!("database `{name}` was not found in application configuration"))
}

fn provider_registry() -> Result<ProviderRegistry, String> {
    #[allow(unused_mut)]
    let mut registry = ProviderRegistry::new();
    #[cfg(feature = "sqlite")]
    registry
        .register(axvora_db::sqlite::SqliteProvider)
        .map_err(|error| error.to_string())?;
    #[cfg(feature = "postgres")]
    registry
        .register(axvora_db::postgres::PostgresProvider)
        .map_err(|error| error.to_string())?;
    #[cfg(feature = "mysql")]
    registry
        .register(axvora_db::mysql::MySqlProvider)
        .map_err(|error| error.to_string())?;
    Ok(registry)
}

fn require_development(file: &std::path::Path, environment: &str) -> Result<(), String> {
    let raw = std::fs::read_to_string(file)
        .map_err(|e| e.to_string())?
        .parse::<toml::Value>()
        .map_err(|_| "invalid application configuration")?;
    let declared = raw
        .get("application")
        .and_then(|a| a.get("environment"))
        .and_then(toml::Value::as_str);
    if !matches!(environment, "development" | "test")
        || declared != Some(environment)
        || std::env::var_os("AXVORA_ENV").is_some_and(|v| v != environment)
    {
        return Err(
            "Database writes require an explicit matching development or test environment".into(),
        );
    }
    Ok(())
}

#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
fn inspection_config(mut database: DatabaseConfig) -> Result<DatabaseConfig, String> {
    let provider = database
        .provider_id()
        .map_err(|error| format!("database `{}`: {error}", database.id))?;
    if provider == "sqlite" && !database.url.contains(":memory:") {
        let (base, query) = database.url.split_once('?').unwrap_or((&database.url, ""));
        let mut params = query
            .split('&')
            .filter(|v| !v.is_empty() && !v.starts_with("mode="))
            .collect::<Vec<_>>();
        if !query.split('&').any(|v| v == "mode=memory") {
            params.push("mode=ro");
            database.url = format!("{base}?{}", params.join("&"));
        }
    }
    Ok(database)
}
