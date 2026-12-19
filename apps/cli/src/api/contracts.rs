use serde_json::{Value, json};
use std::path::Path;

pub(super) fn declared_resource(path: &Path) -> Result<bool, String> {
    let manifest = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())?
        .parse::<toml::Value>()
        .map_err(|e| e.to_string())?;
    match manifest.get("workbench").and_then(|v| v.get("contract")) {
        None => Ok(false),
        Some(v) if v.as_str() == Some("named-resource-v1") => Ok(true),
        Some(_) => Err(format!(
            "Unsupported workbench contract in {}",
            path.display()
        )),
    }
}

pub(super) fn parameters(path: &str, resource: bool) -> Result<Vec<Value>, String> {
    let mut parameters = Vec::new();
    for part in path.split('/').filter(|s| s.contains(['{', '}'])) {
        let name = part
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .ok_or("Malformed path parameter")?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || parameters.iter().any(|v: &Value| v["name"] == name)
        {
            return Err("Invalid or repeated path parameter".into());
        }
        let schema = if resource {
            json!({"type":"integer"})
        } else {
            json!({})
        };
        parameters.push(json!({"name":name,"in":"path","required":true,"schema":schema}));
    }
    Ok(parameters)
}

pub(super) fn describe(
    operation: &mut Value,
    method: &str,
    path: &str,
    service: &str,
) -> Result<(), String> {
    let collection = format!("/{service}");
    let single = path == format!("{collection}/{{id}}");
    if !single && path != collection {
        return Err("Resource contract path does not match service".into());
    }
    let record = json!({"type":"object","required":["id","name"],"properties":{"id":{"type":"integer"},"name":{"type":"string"}}});
    let (status, schema) = match (method, single) {
        ("get", false) => ("200", json!({"type":"array","items":record})),
        ("get" | "put", true) => ("200", record),
        ("post", false) => ("201", record),
        ("delete", true) => ("204", Value::Null),
        _ => return Err("Invalid named-resource-v1 method".into()),
    };
    operation["responses"] =
        json!({"500":{"description":"Internal error"},status:{"description":"Success"}});
    if !schema.is_null() {
        operation["responses"][status]["content"] = json!({"application/json":{"schema":schema}})
    }
    if single {
        operation["responses"]["404"] = json!({"description":"Record not found"});
        operation["responses"]["400"] = json!({"description":"Invalid identifier or input"});
    }
    if matches!(method, "post" | "put") {
        operation["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":["name"],"properties":{"name":{"type":"string"}}}}}});
        operation["responses"]["400"] = json!({"description":"Invalid identifier or JSON"});
        operation["responses"]["422"] = json!({"description":"Invalid name"});
    }
    operation["x-axvora-contract"] = json!("named-resource-v1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_contract_validates_paths_and_response() {
        assert!(parameters("/{id}/{id}", false).is_err());
        assert!(parameters("/x/{bad", false).is_err());
        let mut op = json!({});
        assert!(describe(&mut op, "post", "/x", "x").is_ok());
        assert_eq!(
            op["responses"]["201"]["content"]["application/json"]["schema"]["properties"]["id"]["type"],
            "integer"
        );
        assert!(describe(&mut op, "delete", "/x", "x").is_err());
    }
}
