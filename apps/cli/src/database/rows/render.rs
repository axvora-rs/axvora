#[cfg(feature = "sqlite")]
use serde_json::{Value, json};

#[cfg(feature = "sqlite")]
use super::MAX_TEXT_CHARS;
#[cfg(feature = "sqlite")]
use crate::output::human_line;

#[cfg(feature = "sqlite")]
pub(super) struct TablePage {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Value>,
}

#[cfg(feature = "sqlite")]
pub(super) fn report(
    database: &str,
    table: &str,
    limit: usize,
    offset: usize,
    page: &TablePage,
) -> Value {
    json!({
        "database": database,
        "provider": "sqlite",
        "table": table,
        "limit": limit,
        "offset": offset,
        "row_count": page.rows.len(),
        "columns": page.columns,
        "rows": page.rows,
    })
}

#[cfg(feature = "sqlite")]
pub(super) fn render_human(
    database: &str,
    table: &str,
    limit: usize,
    offset: usize,
    page: &TablePage,
) {
    human_line(&format!(
        "Rows from database `{database}` (sqlite) table `{table}` | limit={limit} offset={offset} rows={}",
        page.rows.len()
    ));
    if page.rows.is_empty() {
        human_line("  No rows");
        return;
    }
    for (index, row) in page.rows.iter().enumerate() {
        human_line(&format!("  [{}]", offset + index));
        let Some(fields) = row.as_object() else {
            continue;
        };
        for column in &page.columns {
            let value = fields.get(column).unwrap_or(&Value::Null);
            human_line(&format!("    {column} = {}", display_value(value)));
        }
    }
}

#[cfg(feature = "sqlite")]
pub(super) fn display_value(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_owned(),
        Value::String(text) => truncate(text),
        other => truncate(&other.to_string()),
    }
}

#[cfg(feature = "sqlite")]
pub(super) fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_CHARS {
        return text.to_owned();
    }
    let mut truncated = text.chars().take(MAX_TEXT_CHARS).collect::<String>();
    truncated.push_str("...");
    truncated
}
