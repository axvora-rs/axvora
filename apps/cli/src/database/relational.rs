//! Server databases expose their own catalog. Keep identifiers out of bound values.
use axvora_db::DatabaseEngine;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Column = (String, String, String, String, String);
type Page<'a> = Option<(&'a str, usize, usize, Option<(&'a str, &'a str)>)>;

pub(super) async fn inspect(
    engine: &dyn DatabaseEngine,
    name: &str,
    page: Page<'_>,
) -> Result<Value, String> {
    let provider = engine.provider_id();
    #[cfg(feature = "postgres")]
    if let Some(db) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        let columns=sqlx::query_as::<_,Column>("SELECT c.table_schema::text,c.table_name::text,c.column_name::text,c.data_type::text,c.is_nullable::text FROM information_schema.columns c JOIN information_schema.tables t USING(table_schema,table_name) WHERE c.table_schema=current_schema() AND t.table_type='BASE TABLE' ORDER BY c.table_name,c.ordinal_position LIMIT 20001").fetch_all(db.pool()).await.map_err(read_error)?;
        return inspect_catalog(
            name,
            provider,
            columns,
            page,
            true,
            async |sql, value: Option<String>| {
                let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
                if let Some(v) = value {
                    query = query.bind(v)
                }
                query.fetch_all(db.pool()).await
            },
        )
        .await;
    }
    #[cfg(feature = "mysql")]
    if let Some(db) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        let columns=sqlx::query_as::<_,Column>("SELECT c.table_schema,c.table_name,c.column_name,c.data_type,c.is_nullable FROM information_schema.columns c JOIN information_schema.tables t USING(table_schema,table_name) WHERE c.table_schema=DATABASE() AND t.table_type='BASE TABLE' ORDER BY c.table_name,c.ordinal_position LIMIT 20001").fetch_all(db.pool()).await.map_err(read_error)?;
        return inspect_catalog(
            name,
            provider,
            columns,
            page,
            false,
            async |sql, value: Option<String>| {
                let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
                if let Some(v) = value {
                    query = query.bind(v)
                }
                query.fetch_all(db.pool()).await
            },
        )
        .await;
    }
    Err(format!("Unsupported schema provider {provider}"))
}

fn read_error(_: sqlx::Error) -> String {
    "Database inspection failed. Check catalog and table read permissions.".into()
}

async fn inspect_catalog(
    name: &str,
    provider: &str,
    columns: Vec<Column>,
    page: Page<'_>,
    pg: bool,
    fetch: impl AsyncFnOnce(String, Option<String>) -> Result<Vec<String>, sqlx::Error>,
) -> Result<Value, String> {
    if columns.len() > 20000 {
        return Err("Schema exceeds 20000 columns".into());
    }
    let mut tables = BTreeMap::<String, Vec<Value>>::new();
    let mut schema = String::new();
    for (namespace, table, column, ty, nullable) in columns {
        schema = namespace;
        tables
            .entry(table)
            .or_default()
            .push(json!({"name":column,"declared_type":ty,"nullable":nullable=="YES"}));
    }
    let Some((table, limit, offset, filter)) = page else {
        let entries = tables
            .into_iter()
            .map(|(name, columns)| json!({"name":name,"columns":columns}))
            .collect::<Vec<_>>();
        return Ok(json!({"database":name,"provider":provider,"schema":schema,"tables":entries}));
    };
    let columns = tables
        .get(table)
        .ok_or("Unknown table in the current schema")?
        .iter()
        .map(|c| c["name"].as_str().ok_or("Missing column name"))
        .collect::<Result<Vec<_>, _>>()?;
    let sql = page_sql(
        &schema,
        table,
        &columns,
        pg,
        limit,
        offset,
        filter.map(|(k, _)| k),
    )?;
    let mut rows = Vec::new();
    for payload in fetch(sql, filter.map(|(_, v)| v.to_owned()))
        .await
        .map_err(read_error)?
    {
        let values: Vec<Option<String>> =
            serde_json::from_str(&payload).map_err(|_| "Unexpected row payload")?;
        if values.len() != columns.len() {
            return Err("Column count mismatch".into());
        }
        rows.push(
            columns
                .iter()
                .zip(values)
                .map(|(k, v)| (k.to_string(), Value::from(v)))
                .collect::<serde_json::Map<_, _>>(),
        );
    }
    Ok(
        json!({"database":name,"provider":provider,"table":table,"limit":limit,"offset":offset,"columns":columns,"row_count":rows.len(),"rows":rows,"format":"text","max_chars":200}),
    )
}

fn page_sql(
    schema: &str,
    table: &str,
    columns: &[&str],
    pg: bool,
    limit: usize,
    offset: usize,
    key: Option<&str>,
) -> Result<String, String> {
    if columns.is_empty() || columns.len() > 96 {
        return Err("Row preview supports 1 to 96 columns".into());
    }
    let quote = |s: &str| {
        if pg {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            format!("`{}`", s.replace('`', "``"))
        }
    };
    let source = format!("{}.{}", quote(schema), quote(table));
    let predicate = if let Some(key) = key {
        if !columns.contains(&key) {
            return Err("Unknown filter column".into());
        }
        let id = quote(key);
        if pg {
            format!(" WHERE {id}::text=$1")
        } else {
            format!(" WHERE CAST({id} AS CHAR CHARACTER SET utf8mb4)=?")
        }
    } else {
        String::new()
    };
    let values = columns
        .iter()
        .map(|column| {
            let id = quote(column);
            if pg {
                format!("LEFT({id}::text,200)")
            } else {
                format!("LEFT(CAST({id} AS CHAR CHARACTER SET utf8mb4),200)")
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let preview = if pg {
        format!("json_build_array({values})::text")
    } else {
        format!("CAST(JSON_ARRAY({values}) AS CHAR CHARACTER SET utf8mb4)")
    };
    Ok(format!(
        "SELECT {preview} FROM {source}{predicate} ORDER BY 1 LIMIT {limit} OFFSET {offset}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_identifiers_stay_quoted() {
        for (pg, quote) in [(true, '"'), (false, '`')] {
            let hostile = format!("t{quote}; DROP TABLE x;--");
            let sql = page_sql("main", &hostile, &["id"], pg, 5, 2, None).unwrap_or_default();
            assert!(sql.contains(&format!("{quote}t{quote}{quote}; DROP TABLE x;--{quote}")));
            assert!(sql.ends_with("LIMIT 5 OFFSET 2"));
        }
    }
}
