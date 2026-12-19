use std::path::PathBuf;

#[cfg(feature = "migrations")]
use super::super::{
    config::load_application_config,
    output::{Signal, human_line, human_status},
};
#[cfg(feature = "migrations")]
use super::{database_connection_error, find_database, provider_registry};

pub(super) async fn execute_migration_view(
    service: String,
    database: Option<String>,
    file: PathBuf,
    directory: Option<PathBuf>,
    plan: bool,
) -> Result<(), String> {
    #[cfg(not(feature = "migrations"))]
    {
        let _ = (service, database, file, directory, plan);
        Err("migration status and planning require the CLI `migrations` feature".into())
    }
    #[cfg(feature = "migrations")]
    {
        let config = load_application_config(&file)?;
        let service_settings = config
            .services
            .get(&service)
            .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
        if !service_settings.enabled {
            return Err(format!(
                "service `{service}` is disabled in the application"
            ));
        }
        let names = select_service_databases(service_settings, &service, database)?;
        let source = directory
            .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
        if !source.is_dir() {
            return Err(format!(
                "migration directory `{}` was not found",
                source.display()
            ));
        }
        let registry = provider_registry()?;
        for name in names {
            let db = find_database(config.databases.clone(), &name)?;
            let engine = registry
                .connect(&db)
                .await
                .map_err(|_| database_connection_error(&db))?;
            let result = database_migration_status(engine.as_ref(), &source).await;
            engine.shutdown().await;
            let statuses = result?;
            if plan {
                let mut pending = false;
                let mut blocked = false;
                for status in statuses {
                    match status.state {
                        axvora_db::MigrationState::Pending => {
                            pending = true;
                            human_status(
                                Signal::Accent,
                                &format!("Apply {} | {}", status.version, status.description),
                            );
                        }
                        axvora_db::MigrationState::ChecksumMismatch => {
                            blocked = true;
                            human_status(
                                Signal::Error,
                                &format!(
                                    "Checksum mismatch | {} | {}",
                                    status.version, status.description
                                ),
                            );
                        }
                        axvora_db::MigrationState::MissingLocalFile => {
                            blocked = true;
                            human_status(
                                Signal::Error,
                                &format!("Missing local migration | {}", status.version),
                            );
                        }
                        axvora_db::MigrationState::Applied => {}
                    }
                }
                if blocked {
                    return Err("migration plan found schema history drift".into());
                }
                if !pending {
                    human_status(
                        Signal::Success,
                        &format!("Database `{name}` is up to date."),
                    );
                }
            } else {
                for status in statuses {
                    human_line(&format!(
                        "  {}  {:?}  reversible={}  {}",
                        status.version, status.state, status.reversible, status.description
                    ));
                }
            }
        }
        Ok(())
    }
}

pub(super) async fn execute_migration_rollback(
    service: String,
    database: Option<String>,
    target: i64,
    confirm: bool,
    file: PathBuf,
    directory: Option<PathBuf>,
) -> Result<(), String> {
    #[cfg(not(feature = "migrations"))]
    {
        let _ = (service, database, target, confirm, file, directory);
        Err("migration rollback requires the CLI `migrations` feature".into())
    }
    #[cfg(feature = "migrations")]
    {
        let config = load_application_config(&file)?;
        if confirm {
            super::require_development(&file, &config.environment)?;
        }
        let service_settings = config
            .services
            .get(&service)
            .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
        if !service_settings.enabled {
            return Err(format!(
                "service `{service}` is disabled in the application"
            ));
        }
        let names = select_service_databases(service_settings, &service, database)?;
        let source = directory
            .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
        if !source.is_dir() {
            return Err(format!(
                "migration directory `{}` was not found",
                source.display()
            ));
        }
        let registry = provider_registry()?;
        for name in names {
            let db = find_database(config.databases.clone(), &name)?;
            let engine = registry
                .connect(&db)
                .await
                .map_err(|_| database_connection_error(&db))?;
            let result: Result<(), String> = async {
                let statuses = database_migration_status(engine.as_ref(), &source).await?;
                let rollback = plan_migration_rollback(&statuses, target)?;
                human_status(
                    Signal::Brand,
                    &format!("Rollback plan | database `{name}` | target {target}"),
                );
                for migration in &rollback {
                    human_status(
                        Signal::Accent,
                        &format!("Revert {} | {}", migration.version, migration.description),
                    );
                }
                if rollback.is_empty() {
                    human_status(
                        Signal::Info,
                        &format!("Database `{name}` is already at or below version {target}."),
                    );
                    return Ok(());
                }
                if !confirm {
                    human_status(
                        Signal::Info,
                        "Plan only | pass `--confirm` to execute these down migrations.",
                    );
                    return Ok(());
                }

                database_migration_rollback(engine.as_ref(), &source, target).await?;
                let after = database_migration_status(engine.as_ref(), &source).await?;
                if after.iter().any(|migration| {
                    migration.state == axvora_db::MigrationState::Applied
                        && migration.version > target
                }) || (target != 0
                    && !after.iter().any(|migration| {
                        migration.version == target
                            && migration.state == axvora_db::MigrationState::Applied
                    }))
                {
                    return Err("migration rollback did not reach the requested version".into());
                }
                human_status(
                    Signal::Success,
                    &format!("Database `{name}` rolled back to version {target}."),
                );
                Ok(())
            }
            .await;
            engine.shutdown().await;
            result?;
        }
        Ok(())
    }
}

#[cfg(feature = "migrations")]
pub(crate) fn plan_migration_rollback(
    statuses: &[axvora_db::MigrationStatus],
    target: i64,
) -> Result<Vec<axvora_db::MigrationStatus>, String> {
    if target < 0 {
        return Err("rollback target must be zero or an applied migration version".into());
    }
    if let Some(status) = statuses.iter().find(|status| {
        matches!(
            status.state,
            axvora_db::MigrationState::ChecksumMismatch
                | axvora_db::MigrationState::MissingLocalFile
        )
    }) {
        return Err(format!(
            "rollback blocked by migration history drift at version {}",
            status.version
        ));
    }
    let applied = statuses
        .iter()
        .filter(|status| status.state == axvora_db::MigrationState::Applied)
        .collect::<Vec<_>>();
    if target == 0 && applied.iter().any(|status| status.version <= 0) {
        return Err("rollback target 0 is reserved; migration versions must be positive".into());
    }
    if target != 0 && !applied.iter().any(|status| status.version == target) {
        return Err(format!(
            "rollback target {target} is not an applied migration version"
        ));
    }
    let mut rollback = applied
        .into_iter()
        .filter(|status| status.version > target)
        .cloned()
        .collect::<Vec<_>>();
    if let Some(status) = rollback.iter().find(|status| !status.reversible) {
        return Err(format!(
            "rollback blocked: migration {} has no down migration",
            status.version
        ));
    }
    rollback.sort_unstable_by_key(|migration| std::cmp::Reverse(migration.version));
    Ok(rollback)
}

#[cfg(feature = "migrations")]
fn select_service_databases(
    service_settings: &axvora_host::ServiceSettings,
    service: &str,
    selected: Option<String>,
) -> Result<Vec<String>, String> {
    match selected {
        Some(database) if service_settings.databases.contains(&database) => Ok(vec![database]),
        Some(database) => Err(format!(
            "service `{service}` does not declare database `{database}`"
        )),
        None if service_settings.databases.len() == 1 => Ok(service_settings.databases.clone()),
        None if service_settings.databases.is_empty() => {
            Err(format!("service `{service}` declares no databases"))
        }
        None => Err(format!(
            "service `{service}` declares multiple databases; select one with `--database`"
        )),
    }
}

#[cfg(feature = "migrations")]
async fn database_migration_status(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
) -> Result<Vec<axvora_db::MigrationStatus>, String> {
    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    let _ = source;
    #[cfg(feature = "sqlite")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "postgres")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "mysql")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}

#[cfg(feature = "migrations")]
async fn database_migration_rollback(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
    target: i64,
) -> Result<(), String> {
    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    let _ = (source, target);
    #[cfg(feature = "sqlite")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "postgres")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "mysql")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}
