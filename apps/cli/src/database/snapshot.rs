use super::{
    database_connection_error, find_database, inspection_config, load_application_config,
    provider_registry, require_development,
};
use std::{fs, path::PathBuf};

pub(super) async fn execute(
    name: String,
    directory: PathBuf,
    file: PathBuf,
    confirm: bool,
) -> Result<(), String> {
    if !confirm {
        return Err(
            "Snapshots contain raw data. Pass --confirm only for a private destination".into(),
        );
    }
    let config = load_application_config(&file)?;
    require_development(&file, &config.environment)?;
    let database = inspection_config(find_database(config.databases, &name)?)?;
    if database
        .provider_id()
        .map_err(|error| format!("database `{}`: {error}", database.id))?
        != "sqlite"
    {
        return Err("Snapshot export requires SQLite".into());
    }
    let engine = provider_registry()?
        .connect(&database)
        .await
        .map_err(|_| database_connection_error(&database))?;
    let result = async {
        let db = engine
            .native_handle()
            .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
            .ok_or("SQLite provider unavailable")?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&directory)
            .map_err(|e| format!("Expected a new private snapshot directory: {e}"))?;
        let output = directory
            .canonicalize()
            .map_err(|e| e.to_string())?
            .join("snapshot.db");
        sqlx::query("VACUUM INTO ?")
            .bind(output.to_str().ok_or("Expected UTF-8 snapshot path")?)
            .execute(db.pool())
            .await
            .map_err(|_| "SQLite snapshot failed. Treat any partial output as sensitive.")?;
        crate::output::human_line(&format!("Snapshot contains raw data: {}", output.display()));
        Ok(())
    }
    .await;
    engine.shutdown().await;
    result
}
