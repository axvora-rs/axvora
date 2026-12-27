use std::path::Path;

pub(super) fn validate(root: &Path, database: &str, name: &str) -> Result<(), String> {
    let config = crate::config::load_application_config(&root.join("axvora.toml"))?;
    let db = crate::database::find_database(config.databases, database)?;
    let provider = db.provider_id().map_err(|error| error.to_string())?;
    if provider != "sqlite" {
        return Err("this resource template requires a configured SQLite database".into());
    }
    let dir = root.join("migrations");
    let metadata = match dir.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "{} is missing; create the project migration directory before scaffolding a database resource",
                dir.display()
            ));
        }
        Err(error) => return Err(format!("{}: {error}", dir.display())),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "refusing unsafe migration directory: {}",
            dir.display()
        ));
    }
    if name.len() > 63 {
        return Err("SQLite resource names must be at most 63 bytes".into());
    }
    Ok(())
}

pub(super) fn migration(name: &str) -> String {
    format!(
        "CREATE TABLE \"{name}\" (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120));\n"
    )
}

pub(super) const REPOSITORY: &str = r#"
use axvora_core::ServiceContext;
use axvora_db::{DatabaseHandle, sqlite::SqliteDatabase};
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

#[cfg(test)]
mod tests {
    use super::validate;
    use std::{fs, path::Path};

    fn project(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
        fs::write(
            root.join("axvora.toml"),
            "[application]\nname = \"sample\"\nenvironment = \"development\"\n\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n",
        )?;
        Ok(())
    }

    #[test]
    fn reports_a_missing_migration_directory_separately() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = tempfile::tempdir()?;
        project(root.path())?;
        let error = match validate(root.path(), "local", "accounts") {
            Ok(()) => return Err("missing migration directory must fail".into()),
            Err(error) => error,
        };
        assert!(error.contains("migrations is missing"), "{error}");
        Ok(())
    }

    #[test]
    fn refuses_a_non_directory_migration_path() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        project(root.path())?;
        fs::write(root.path().join("migrations"), "developer data")?;
        let error = match validate(root.path(), "local", "accounts") {
            Ok(()) => return Err("a file cannot serve as the migration directory".into()),
            Err(error) => error,
        };
        assert!(
            error.contains("refusing unsafe migration directory"),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(root.path().join("migrations"))?,
            "developer data"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlinked_migration_directory() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let target = tempfile::tempdir()?;
        project(root.path())?;
        std::os::unix::fs::symlink(target.path(), root.path().join("migrations"))?;
        let error = match validate(root.path(), "local", "accounts") {
            Ok(()) => {
                return Err("a symlink cannot establish a managed migration boundary".into());
            }
            Err(error) => error,
        };
        assert!(
            error.contains("refusing unsafe migration directory"),
            "{error}"
        );
        Ok(())
    }
}
