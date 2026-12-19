use std::{collections::BTreeSet, fs, path::Path};

pub(super) fn required_string(table: &toml::Value, key: &str) -> Result<String, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("workspace setting `{key}` must be a string"))
}

pub(super) fn toml_string(value: String) -> String {
    toml::Value::String(value).to_string()
}

pub(super) fn validate_service_cargo_manifest(
    manifest: &toml::Value,
    name: &str,
    service_directory: &Path,
    facade_path: &Path,
) -> Result<BTreeSet<String>, String> {
    let package_name = manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str);
    if package_name != Some(format!("axvora-service-{name}").as_str()) {
        return Err(format!(
            "service `{name}` package must be named `axvora-service-{name}`"
        ));
    }
    let dependencies = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "service Cargo.toml must define [dependencies]".to_owned())?;
    if dependencies.len() != 2
        || !dependencies.contains_key("async-trait")
        || !dependencies.contains_key("axvora")
        || manifest.get("dev-dependencies").is_some()
        || manifest.get("build-dependencies").is_some()
        || manifest.get("features").is_some()
        || manifest.get("target").is_some()
        || manifest.get("bin").is_some()
        || manifest.get("example").is_some()
        || manifest.get("test").is_some()
        || manifest.get("bench").is_some()
    {
        return Err(format!(
            "service `{name}` uses Cargo targets or dependencies outside the supported scaffold contract; resolve them before extraction"
        ));
    }
    let axvora_table = dependencies["axvora"]
        .as_table()
        .ok_or_else(|| "service `axvora` dependency must specify a local path".to_owned())?;
    let source_path = axvora_table
        .get("path")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| "service `axvora` dependency must specify a local path".to_owned())?;
    let source_path = service_directory
        .join(source_path)
        .canonicalize()
        .map_err(|error| format!("service `axvora` dependency path is invalid: {error}"))?;
    let facade_path = facade_path
        .canonicalize()
        .map_err(|error| format!("AXVORA facade path is invalid: {error}"))?;
    if source_path != facade_path {
        return Err("service `axvora` dependency must target the public facade crate".into());
    }

    let mut features = BTreeSet::new();
    if let Some(feature_values) = axvora_table.get("features") {
        let feature_values = feature_values
            .as_array()
            .ok_or_else(|| "`axvora` dependency features must be an array".to_owned())?;
        for feature in feature_values {
            let feature = feature
                .as_str()
                .ok_or_else(|| "`axvora` dependency features must be strings".to_owned())?;
            features.insert(feature.to_owned());
        }
    }
    let facade_manifest_path = facade_path.join("Cargo.toml");
    let facade_manifest_source = fs::read_to_string(&facade_manifest_path)
        .map_err(|error| format!("{}: {error}", facade_manifest_path.display()))?;
    let facade_manifest: toml::Value = toml::from_str(&facade_manifest_source)
        .map_err(|error| format!("{}: {error}", facade_manifest_path.display()))?;
    let available_features = facade_manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "AXVORA facade has no feature catalog".to_owned())?;
    if let Some(feature) = features
        .iter()
        .find(|feature| !available_features.contains_key(feature.as_str()))
    {
        return Err(format!(
            "service `{name}` requests unknown AXVORA facade feature `{feature}`"
        ));
    }
    Ok(features)
}
