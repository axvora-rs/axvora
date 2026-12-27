use std::path::PathBuf;

#[cfg(feature = "sqlite")]
use axvora_db::DatabaseEngine;

#[cfg(any(feature = "postgres", feature = "mysql"))]
use super::super::output::human_line;
#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
use super::super::{config::load_application_config, output::stdout_line};
#[cfg(feature = "sqlite")]
use super::schema::validate_schema_size;
#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
use super::{database_connection_error, find_database, provider_registry};

#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
const MAX_LIMIT: usize = 500;
#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
const MAX_OFFSET: usize = 1_000_000;
#[cfg(feature = "sqlite")]
const MAX_TEXT_CHARS: usize = 200;

#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
fn validate_page(limit: usize, offset: usize) -> Result<(), String> {
    if limit == 0 || limit > MAX_LIMIT {
        return Err(format!("row limit must be between 1 and {MAX_LIMIT}"));
    }
    if offset > MAX_OFFSET {
        return Err(format!("row offset must be at most {MAX_OFFSET}"));
    }
    Ok(())
}

pub(super) async fn execute(
    name: String,
    table: String,
    limit: usize,
    offset: usize,
    file: PathBuf,
    json_output: bool,
    filter: Option<String>,
) -> Result<(), String> {
    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    {
        let _ = (name, table, limit, offset, file, json_output, filter);
        Err("database row browsing requires a CLI build with sqlite, postgres or mysql".to_owned())
    }
    #[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
    {
        validate_page(limit, offset)?;
        let filter = filter
            .as_deref()
            .map(|s| {
                s.split_once('=')
                    .filter(|(k, v)| !k.is_empty() && v.len() <= 1024)
                    .ok_or("Expected column=value with at most 1024 value bytes")
            })
            .transpose()?;
        let config = load_application_config(&file)?;
        let database = super::inspection_config(find_database(config.databases, &name)?)?;
        let registry = provider_registry()?;
        let engine = registry
            .connect(&database)
            .await
            .map_err(|_| database_connection_error(&database))?;
        #[cfg(any(feature = "postgres", feature = "mysql"))]
        if engine.provider_id() != "sqlite" {
            let result = super::relational::inspect(
                engine.as_ref(),
                &name,
                Some((&table, limit, offset, filter)),
            )
            .await;
            engine.shutdown().await;
            let result = result?;
            if json_output {
                return stdout_line(&result.to_string());
            }
            human_line(&serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?);
            return Ok(());
        }
        #[cfg(not(feature = "sqlite"))]
        {
            engine.shutdown().await;
            Err("sqlite is not enabled".into())
        }
        #[cfg(feature = "sqlite")]
        {
            let browsed = browse_engine(engine.as_ref(), &table, limit, offset, filter).await;
            engine.shutdown().await;
            let page = browsed?;
            let database_id = database.id.to_string();

            if json_output {
                return stdout_line(
                    &report(&database_id, &table, limit, offset, &page).to_string(),
                );
            }
            render_human(&database_id, &table, limit, offset, &page);
            Ok(())
        }
    }
}

#[cfg(feature = "sqlite")]
async fn browse_engine(
    engine: &dyn DatabaseEngine,
    table: &str,
    limit: usize,
    offset: usize,
    filter: Option<(&str, &str)>,
) -> Result<TablePage, String> {
    let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    else {
        return Err(format!(
            "row browsing for provider `{}` is not supported by this CLI build",
            engine.provider_id()
        ));
    };
    let schema = axvora_db::sqlite::inspect_schema(database.pool())
        .await
        .map_err(|error| error.to_string())?;
    validate_schema_size(&schema)?;
    let table_schema = schema.tables.get(table).ok_or_else(|| {
        format!("table `{table}` was not found; run `axvora db schema` to list tables")
    })?;
    let columns = table_schema
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect::<Vec<_>>();
    if columns.is_empty() {
        return Err(format!("table `{table}` has no readable columns"));
    }
    if columns.len() > 96 {
        return Err("Row preview supports at most 96 columns".into());
    }
    if filter.is_some_and(|(key, _)| !columns.iter().any(|c| c == key)) {
        return Err("Unknown filter column".into());
    }
    let query = page_query(&columns, table, limit, offset, filter.map(|(key, _)| key));
    // The only interpolated values are identifiers taken from the inspected
    // schema (and quoted) plus validated integer bounds; no user text is inlined.
    let mut statement =
        sqlx::query_scalar::<sqlx::Sqlite, Option<String>>(sqlx::AssertSqlSafe(query));
    if let Some((_, value)) = filter {
        statement = statement.bind(value);
    }
    let payload = statement
        .fetch_one(database.pool())
        .await
        .map_err(|error| format!("failed to read rows from table `{table}`: {error}"))?;
    let rows = payload
        .as_deref()
        .map_or_else(|| Ok(Vec::new()), decode_rows)?;
    Ok(TablePage { columns, rows })
}

#[cfg(feature = "sqlite")]
mod query;
#[cfg(feature = "sqlite")]
mod render;

#[cfg(feature = "sqlite")]
use query::{decode_rows, page_query};
#[cfg(feature = "sqlite")]
use render::{TablePage, render_human, report};

#[cfg(test)]
mod tests {
    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    #[tokio::test]
    async fn rows_command_explains_required_provider_feature() {
        let error = super::execute(
            "memory".to_owned(),
            "accounts".to_owned(),
            10,
            0,
            "missing.toml".into(),
            false,
            None,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("feature-disabled row browsing must fail"));

        assert!(error.contains("requires a CLI build with sqlite, postgres or mysql"));
    }

    #[cfg(feature = "sqlite")]
    async fn memory_engine() -> std::sync::Arc<dyn axvora_db::DatabaseEngine> {
        use axvora_db::{DatabaseConfig, DatabaseId, DatabaseProvider};

        let config = DatabaseConfig::new(
            DatabaseId::new("memory").unwrap_or_else(|error| panic!("database id: {error}")),
            "sqlite::memory:",
        )
        .unwrap_or_else(|error| panic!("database config: {error}"));
        axvora_db::sqlite::SqliteProvider
            .connect(&config)
            .await
            .unwrap_or_else(|error| panic!("connect in-memory SQLite: {error}"))
    }

    #[cfg(feature = "sqlite")]
    fn sqlite_pool(engine: &dyn axvora_db::DatabaseEngine) -> &sqlx::SqlitePool {
        engine
            .native_handle()
            .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
            .unwrap_or_else(|| panic!("sqlite native handle"))
            .pool()
    }

    #[cfg(feature = "sqlite")]
    async fn seed_accounts(engine: &dyn axvora_db::DatabaseEngine) {
        let pool = sqlite_pool(engine);
        sqlx::query(
            "CREATE TABLE accounts (id INTEGER PRIMARY KEY, email TEXT, balance REAL, token BLOB)",
        )
        .execute(pool)
        .await
        .unwrap_or_else(|error| panic!("create table: {error}"));
        sqlx::query(
            "INSERT INTO accounts (id, email, balance, token) \
             VALUES (1, 'a@example.com', 1.5, X'00FF'), (2, NULL, NULL, NULL)",
        )
        .execute(pool)
        .await
        .unwrap_or_else(|error| panic!("insert rows: {error}"));
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn rows_are_read_only_and_preserve_types() {
        let engine = memory_engine().await;
        seed_accounts(engine.as_ref()).await;

        let page = super::browse_engine(engine.as_ref(), "accounts", 10, 0, None)
            .await
            .unwrap_or_else(|error| panic!("browse rows: {error}"));

        assert_eq!(page.columns, vec!["id", "email", "balance", "token"]);
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.rows[0]["id"], 1);
        assert_eq!(page.rows[0]["email"], "a@example.com");
        assert_eq!(page.rows[0]["balance"], 1.5);
        assert_eq!(page.rows[0]["token"], "blob:2B:0x00FF");
        assert_eq!(page.rows[1]["email"], serde_json::Value::Null);
        engine.shutdown().await;
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn rows_support_bounded_pagination() {
        let engine = memory_engine().await;
        seed_accounts(engine.as_ref()).await;

        let page = super::browse_engine(engine.as_ref(), "accounts", 1, 1, None)
            .await
            .unwrap_or_else(|error| panic!("browse rows: {error}"));

        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0]["id"], 2);
        for (value, count) in [("2", 1), ("2 OR 1=1", 0)] {
            let filtered =
                super::browse_engine(engine.as_ref(), "accounts", 1, 0, Some(("id", value)))
                    .await
                    .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(filtered.rows.len(), count);
        }
        engine.shutdown().await;
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn unknown_tables_are_rejected_against_the_inspected_schema() {
        let engine = memory_engine().await;
        seed_accounts(engine.as_ref()).await;

        let error = super::browse_engine(
            engine.as_ref(),
            "accounts; DROP TABLE accounts",
            10,
            0,
            None,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("unknown table must fail"));

        assert!(error.contains("was not found"));
        engine.shutdown().await;
    }

    #[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
    #[test]
    fn page_bounds_are_enforced() {
        assert!(super::validate_page(0, 0).is_err());
        assert!(super::validate_page(super::MAX_LIMIT + 1, 0).is_err());
        assert!(super::validate_page(10, super::MAX_OFFSET + 1).is_err());
        assert!(super::validate_page(1, 0).is_ok());
        assert!(super::validate_page(super::MAX_LIMIT, super::MAX_OFFSET).is_ok());
    }
}
