#[allow(unused_variables)]
pub(super) async fn run_database_migrations(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
) -> Result<(), String> {
    #[cfg(all(feature = "sqlite", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(all(feature = "postgres", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(all(feature = "mysql", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}
