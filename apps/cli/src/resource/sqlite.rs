use std::path::Path;

pub(super) fn validate(root: &Path, database: &str, name: &str) -> Result<(), String> {
    let config = crate::config::load_application_config(&root.join("axvora.toml"))?;
    let db = crate::database::find_database(config.databases, database)?;
    if db.provider_id().ok() != Some("sqlite") {
        return Err("this resource template requires a configured SQLite database".into());
    }
    let dir = root.join("migrations");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) || name.len() > 63 {
        return Err(
            "use a project created with new --sqlite and a name up to 63 characters".into(),
        );
    }
    Ok(())
}

pub(super) fn migration(name: &str) -> String {
    format!(
        "CREATE TABLE \"{name}\" (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120));\n"
    )
}

pub(super) const REPOSITORY: &str = r#"
use crate::{database::{DatabaseHandle, sqlite::SqliteDatabase}, ServiceContext};
use std::sync::{Arc, OnceLock};
use sqlx::SqlitePool;

#[derive(Clone, Default)]
struct Repository(Arc<OnceLock<SqlitePool>>);

impl Repository {
    fn pool(&self) -> Result<&SqlitePool, sqlx::Error> {
        self.0.get().ok_or(sqlx::Error::PoolClosed)
    }

    async fn list(&self) -> Result<Vec<@TYPE@Record>, sqlx::Error> {
        let rows: Vec<(i64, String)> = sqlx::query_as("SELECT id,name FROM \"@NAME@\" ORDER BY id LIMIT 500")
            .fetch_all(self.pool()?).await?;
        Ok(rows.into_iter().map(|(id, name)| @TYPE@Record { id, name }).collect())
    }

    async fn get(&self, id: i64) -> Result<Option<@TYPE@Record>, sqlx::Error> {
        let name = sqlx::query_scalar("SELECT name FROM \"@NAME@\" WHERE id = ?")
            .bind(id).fetch_optional(self.pool()?).await?;
        Ok(name.map(|name| @TYPE@Record { id, name }))
    }

    async fn create(&self, name: String) -> Result<@TYPE@Record, sqlx::Error> {
        let id = sqlx::query("INSERT INTO \"@NAME@\" (name) VALUES (?)")
            .bind(&name).execute(self.pool()?).await?.last_insert_rowid();
        Ok(@TYPE@Record { id, name })
    }

    async fn update(&self, id: i64, name: String) -> Result<Option<@TYPE@Record>, sqlx::Error> {
        let result = sqlx::query("UPDATE \"@NAME@\" SET name = ? WHERE id = ?")
            .bind(&name).bind(id).execute(self.pool()?).await?;
        Ok((result.rows_affected() == 1).then_some(@TYPE@Record { id, name }))
    }

    async fn delete(&self, id: i64) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query("DELETE FROM \"@NAME@\" WHERE id = ?")
            .bind(id).execute(self.pool()?).await?.rows_affected() == 1)
    }
}
"#;

pub(super) const START: &str = r#"
    async fn start(&mut self, context: &ServiceContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let handle = context.resource::<DatabaseHandle>(@DATABASE@).ok_or("missing database handle")?;
        let pool = handle.engine().native_handle().downcast_ref::<SqliteDatabase>()
            .ok_or("expected SQLite provider")?.pool();
        sqlx::query("SELECT id,name FROM \"@NAME@\" LIMIT 0").execute(pool).await?;
        self.repository.0.set(pool.clone()).map_err(|_| "repository already started")?;
        Ok(())
    }
"#;

pub(super) fn write_pair(root: &Path, name: &str) -> Result<Vec<std::path::PathBuf>, String> {
    let files = crate::database::create_migration_files(name, &root.join("migrations"), true)?;
    let result = crate::file_ops::atomic_write(&files[0], &migration(name)).and_then(|_| {
        crate::file_ops::atomic_write(&files[1], &format!("DROP TABLE \"{name}\";\n"))
    });
    if let Err(error) = result {
        remove_pair(&files)?;
        return Err(format!("cannot write migration: {error}"));
    }
    Ok(files)
}

pub(super) fn remove_pair(files: &[std::path::PathBuf]) -> Result<(), String> {
    for file in files {
        std::fs::remove_file(file).map_err(|error| format!("{}: {error}", file.display()))?;
    }
    Ok(())
}
