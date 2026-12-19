use std::{fs, path::Path, str::FromStr};

use toml_edit::{DocumentMut, Item, Table, value};

pub(super) fn validate_name(name: &str) -> Result<(), String> {
    let mut bytes = name.bytes();
    if !matches!(bytes.next(), Some(b'a'..=b'z'))
        || !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err("resource names must start with a lowercase ASCII letter and contain only lowercase letters, digits, or underscores".to_owned());
    }
    Ok(())
}

pub(super) fn validate_project_manifest(source: &str) -> Result<(), String> {
    let manifest: toml::Value =
        toml::from_str(source).map_err(|error| format!("Cargo.toml is invalid: {error}"))?;
    for dependency in ["serde", "serde_json"] {
        if manifest
            .get("dependencies")
            .and_then(|dependencies| dependencies.get(dependency))
            .is_none()
        {
            return Err(format!(
                "Cargo.toml must declare `{dependency}` before generating a resource"
            ));
        }
    }
    if manifest
        .get("dev-dependencies")
        .and_then(|dependencies| dependencies.get("tower"))
        .is_none()
    {
        return Err(
            "Cargo.toml must declare the `tower` dev dependency to compile generated CRUD tests"
                .to_owned(),
        );
    }
    Ok(())
}

pub(super) fn register_service(
    source: &str,
    name: &str,
    database: Option<&str>,
) -> Result<String, String> {
    let mut document = DocumentMut::from_str(source)
        .map_err(|error| format!("axvora.toml is invalid: {error}"))?;
    if !document.as_table().contains_key("services") {
        document["services"] = Item::Table(Table::new());
    }
    let services = document["services"]
        .as_table_mut()
        .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
    if services.contains_key(name) {
        return Err(format!(
            "resource `{name}` already has a service configuration"
        ));
    }
    let mut settings = Table::new();
    settings.insert("enabled", value(true));
    if let Some(db) = database {
        let mut databases = toml_edit::Array::new();
        databases.push(db);
        settings.insert("databases", value(databases));
    }
    services.insert(name, Item::Table(settings));
    Ok(document.to_string())
}

pub(super) fn insert_after_marker(source: &str, marker: &str, content: &str) -> String {
    let (before, after) = source.split_once(marker).unwrap_or((source, ""));
    format!("{before}{content}\n{marker}{after}")
}

pub(super) fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{insert_after_marker, register_service, validate_name};

    #[test]
    fn resource_names_are_confined_to_module_identifiers() {
        assert!(validate_name("accounts").is_ok());
        assert!(validate_name("1bad").is_err());
        assert!(validate_name("bad-name").is_err());
        assert!(validate_name("../bad").is_err());
    }

    #[test]
    fn service_registration_is_toml_aware() {
        let source = "[project]\nname = \"demo\"\n";
        let updated =
            register_service(source, "accounts", None).unwrap_or_else(|error| panic!("{error}"));
        assert!(updated.contains("[services.accounts]"));
        assert!(updated.contains("enabled = true"));
    }

    #[test]
    fn markers_are_inserted_before_existing_trailing_content() {
        let source = "a\n// AXVORA_RESOURCE_MODULES\nz\n";
        let updated = insert_after_marker(source, "// AXVORA_RESOURCE_MODULES", "b");
        assert_eq!(updated, "a\nb\n// AXVORA_RESOURCE_MODULES\nz\n");
    }
}
