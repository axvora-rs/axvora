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
