use std::path::PathBuf;

#[cfg(feature = "sqlite")]
use axvora_db::DatabaseEngine;
#[cfg(feature = "sqlite")]
use serde_json::{Value, json};

#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
use super::super::{
    config::load_application_config,
    output::{human_line, stdout_line},
};
#[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
use super::{database_connection_error, find_database, provider_registry};

#[cfg(feature = "sqlite")]
const MAX_SCHEMA_TABLES: usize = 2_000;
#[cfg(feature = "sqlite")]
const MAX_SCHEMA_COLUMNS: usize = 20_000;
#[cfg(feature = "sqlite")]
const MAX_SCHEMA_INDEXES: usize = 20_000;

pub(super) async fn execute(name: String, file: PathBuf, json_output: bool) -> Result<(), String> {
    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    {
        let _ = (name, file, json_output);
        Err(
            "database schema inspection requires a CLI build with sqlite, postgres or mysql"
                .to_owned(),
        )
    }
    #[cfg(any(feature = "sqlite", feature = "postgres", feature = "mysql"))]
    {
        let config = load_application_config(&file)?;
        let database = super::inspection_config(find_database(config.databases, &name)?)?;
        let registry = provider_registry()?;
        let engine = registry
            .connect(&database)
            .await
            .map_err(|_| database_connection_error(&database))?;
        #[cfg(any(feature = "postgres", feature = "mysql"))]
        if engine.provider_id() != "sqlite" {
            let result = super::relational::inspect(engine.as_ref(), &name, None).await;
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
            let inspected = inspect_engine(engine.as_ref()).await;
            engine.shutdown().await;
            let schema = inspected?;

            if json_output {
                return stdout_line(
                    &schema_report(
                        &database.id.to_string(),
                        database.provider_id().unwrap_or("unknown"),
                        &schema,
                    )
                    .to_string(),
                );
            }
            human_line(&format!(
                "Schema for database `{}` ({})",
                database.id,
                database.provider_id().unwrap_or("unknown")
            ));
            if schema.tables.is_empty() {
                human_line("  No user tables found");
            }
            for (table_name, table) in &schema.tables {
                human_line(&format!("  {table_name}"));
                for column in &table.columns {
                    human_line(&format!(
                        "    {} {}{}{}",
                        column.name,
                        if column.declared_type.is_empty() {
                            "<untyped>"
                        } else {
                            &column.declared_type
                        },
                        if column.nullable {
                            " NULL"
                        } else {
                            " NOT NULL"
                        },
                        if column.primary_key {
                            " PRIMARY KEY"
                        } else {
                            ""
                        }
                    ));
                }
                for index in &table.indexes {
                    human_line(&format!("    INDEX {index}"));
                }
            }
            Ok(())
        }
    }
}

#[cfg(feature = "sqlite")]
async fn inspect_engine(engine: &dyn DatabaseEngine) -> Result<axvora_db::sqlite::Schema, String> {
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        let schema = axvora_db::sqlite::inspect_schema(database.pool())
            .await
            .map_err(|error| error.to_string())?;
        validate_schema_size(&schema)?;
        return Ok(schema);
    }
    Err(format!(
        "schema inspection for provider `{}` is not supported by this CLI build",
        engine.provider_id()
    ))
}

#[cfg(feature = "sqlite")]
pub(super) fn validate_schema_size(schema: &axvora_db::sqlite::Schema) -> Result<(), String> {
    let column_count = schema.tables.values().fold(0usize, |total, table| {
        total.saturating_add(table.columns.len())
    });
    let index_count = schema.tables.values().fold(0usize, |total, table| {
        total.saturating_add(table.indexes.len())
    });
    if schema.tables.len() > MAX_SCHEMA_TABLES
        || column_count > MAX_SCHEMA_COLUMNS
        || index_count > MAX_SCHEMA_INDEXES
    {
        return Err(format!(
            "database schema exceeds the inspection limits ({MAX_SCHEMA_TABLES} tables, {MAX_SCHEMA_COLUMNS} columns, {MAX_SCHEMA_INDEXES} indexes)"
        ));
    }
    Ok(())
}

#[cfg(feature = "sqlite")]
fn schema_report(database: &str, provider: &str, schema: &axvora_db::sqlite::Schema) -> Value {
    let tables = schema
        .tables
        .iter()
        .map(|(name, table)| {
            json!({
                "name": name,
                "columns": table.columns.iter().map(|column| json!({
                    "name": column.name,
                    "declared_type": column.declared_type,
                    "nullable": column.nullable,
                    "primary_key": column.primary_key,
                })).collect::<Vec<_>>(),
                "indexes": table.indexes,
            })
        })
        .collect::<Vec<_>>();
    json!({"database": database, "provider": provider, "tables": tables})
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn schema_inspection_uses_the_registered_sqlite_provider() {
        use axvora_db::{DatabaseConfig, DatabaseId, DatabaseProvider};

        let config = DatabaseConfig::new(
            DatabaseId::new("memory").unwrap_or_else(|error| panic!("database id: {error}")),
            "sqlite::memory:",
        )
        .unwrap_or_else(|error| panic!("database config: {error}"));
        let engine = axvora_db::sqlite::SqliteProvider
            .connect(&config)
            .await
            .unwrap_or_else(|error| panic!("connect in-memory SQLite: {error}"));

        let schema = super::inspect_engine(engine.as_ref())
            .await
            .unwrap_or_else(|error| panic!("inspect SQLite schema: {error}"));

        assert!(schema.tables.is_empty());
        engine.shutdown().await;
    }

    #[cfg(feature = "sqlite")]
    #[test]
    fn schema_json_contains_only_table_metadata() {
        use std::collections::BTreeMap;

        use axvora_db::sqlite::{ColumnSchema, Schema, TableSchema};

        let schema = Schema {
            tables: BTreeMap::from([(
                "accounts".to_owned(),
                TableSchema {
                    columns: vec![ColumnSchema {
                        name: "id".to_owned(),
                        declared_type: "INTEGER".to_owned(),
                        nullable: false,
                        primary_key: true,
                    }],
                    indexes: vec!["accounts_email_idx".to_owned()],
                },
            )]),
        };

        let report = super::schema_report("primary", "sqlite", &schema);

        assert_eq!(report["database"], "primary");
        assert_eq!(report["tables"][0]["name"], "accounts");
        assert_eq!(report["tables"][0]["columns"][0]["primary_key"], true);
        assert!(report.get("url").is_none());
    }

    #[cfg(not(any(feature = "sqlite", feature = "postgres", feature = "mysql")))]
    #[tokio::test]
    async fn schema_command_explains_required_provider_feature() {
        let error = super::execute("memory".to_owned(), "missing.toml".into(), false)
            .await
            .err()
            .unwrap_or_else(|| panic!("feature-disabled schema inspection must fail"));

        assert!(error.contains("requires a CLI build with sqlite, postgres or mysql"));
    }
}
