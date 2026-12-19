#[cfg(feature = "sqlite")]
use serde_json::Value;

use super::MAX_TEXT_CHARS;

#[cfg(feature = "sqlite")]
pub(super) fn page_query(
    columns: &[String],
    table: &str,
    limit: usize,
    offset: usize,
    key: Option<&str>,
) -> String {
    let predicate = key
        .map(|k| format!(" WHERE CAST({} AS TEXT)=?", quote_identifier(k)))
        .unwrap_or_default();
    let pairs = columns
        .iter()
        .map(|column| format!("{}, {}", quote_text(column), value_expression(column)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT json_group_array(json_object({pairs})) \
         FROM (SELECT * FROM {}{predicate} LIMIT {limit} OFFSET {offset})",
        quote_identifier(table)
    )
}

#[cfg(feature = "sqlite")]
pub(super) fn value_expression(column: &str) -> String {
    let identifier = quote_identifier(column);
    format!(
        "CASE typeof({identifier}) \
         WHEN 'blob' THEN 'blob:' || length({identifier}) || 'B:0x' || hex(substr({identifier}, 1, 32)) \
         WHEN 'text' THEN substr({identifier},1,{MAX_TEXT_CHARS}) WHEN 'null' THEN NULL \
         ELSE {identifier} END"
    )
}

#[cfg(feature = "sqlite")]
pub(super) fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(feature = "sqlite")]
pub(super) fn quote_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(feature = "sqlite")]
pub(super) fn decode_rows(payload: &str) -> Result<Vec<Value>, String> {
    let rows = serde_json::from_str::<Vec<Value>>(payload)
        .map_err(|error| format!("database returned an unexpected row payload: {error}"))?;
    if rows.iter().any(|row| !row.is_object()) {
        return Err("database returned a row that is not a JSON object".to_owned());
    }
    Ok(rows)
}
