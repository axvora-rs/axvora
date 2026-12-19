use super::validate_service_name;
use crate::file_ops::atomic_write;
use axvora_core::ServiceDescriptor;
use std::{fs, path::Path, str::FromStr};
use toml_edit::{DocumentMut, Item};

pub(crate) fn configured_service_enabled(
    document: &DocumentMut,
    name: &str,
) -> Result<bool, String> {
    let Some(services) = document.get("services") else {
        return Ok(true);
    };
    let Some(services) = services.as_table_like() else {
        return Err("axvora.toml [services] must be a table".to_owned());
    };
    let Some(settings) = services.get(name) else {
        return Ok(true);
    };
    let Some(settings) = settings.as_table_like() else {
        return Err(format!("axvora.toml [services.{name}] must be a table"));
    };
    match settings.get("enabled") {
        None => Ok(true),
        Some(enabled) => enabled
            .as_bool()
            .ok_or_else(|| format!("axvora.toml [services.{name}].enabled must be a boolean")),
    }
}

pub(crate) fn remove_service(
    root: &Path,
    name: &str,
    confirm: bool,
    descriptors: &[ServiceDescriptor],
) -> Result<String, String> {
    validate_service_name(name)?;

    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let manifest = root.join("Cargo.toml");
    let config_path = root.join("axvora.toml");
    let services_root = root.join("services");
    let services_metadata = fs::symlink_metadata(&services_root)
        .map_err(|error| format!("{}: {error}", services_root.display()))?;
    if !services_metadata.file_type().is_dir() {
        return Err(format!(
            "services path must be a real directory: {}",
            services_root.display()
        ));
    }
    let service_dir = services_root.join(name);

    let config_source = fs::read_to_string(&config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let document = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;

    // Check for enabled dependents.
    let mut enabled_map = std::collections::BTreeMap::new();
    for d in descriptors {
        enabled_map.insert(
            d.id.as_str().to_owned(),
            configured_service_enabled(&document, d.id.as_str())?,
        );
    }
    for d in descriptors {
        if d.id.as_str() == name {
            continue;
        }
        if !enabled_map.get(d.id.as_str()).copied().unwrap_or(true) {
            continue;
        }
        for dep in &d.dependencies {
            if !dep.optional && dep.service.as_str() == name {
                return Err(format!(
                    "service `{}` requires service `{}`; disable or remove it first",
                    d.id.as_str(),
                    name
                ));
            }
        }
    }

    if !confirm {
        return Ok(format!(
            "Removal plan for service `{name}`. Re-run with --confirm to archive services/{name} into .axvora-removed-services/{name} and update Cargo.toml/axvora.toml."
        ));
    }

    let service_metadata = fs::symlink_metadata(&service_dir)
        .map_err(|error| format!("{}: {error}", service_dir.display()))?;
    if !service_metadata.file_type().is_dir() {
        return Err(format!(
            "service `{name}` must be a real directory at {}",
            service_dir.display()
        ));
    }

    // Archive service directory.
    let archive_root = root.join(".axvora-removed-services");
    match fs::symlink_metadata(&archive_root) {
        Ok(metadata) if metadata.file_type().is_dir() => {}
        Ok(_) => {
            return Err(format!(
                "archive path must be a real directory: {}",
                archive_root.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&archive_root)
                .map_err(|error| format!("{}: {error}", archive_root.display()))?;
        }
        Err(error) => return Err(format!("{}: {error}", archive_root.display())),
    }
    let archive_dir = archive_root.join(name);
    match fs::symlink_metadata(&archive_dir) {
        Ok(_) => return Err(format!("archive already exists: {}", archive_dir.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", archive_dir.display())),
    }
    fs::rename(&service_dir, &archive_dir)
        .map_err(|error| format!("failed to archive {}: {error}", service_dir.display()))?;

    // Update Cargo.toml workspace members.
    let cargo_source = fs::read_to_string(&manifest)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;
    let updated_cargo = remove_workspace_member(&cargo_source, &format!("services/{name}"))?;
    atomic_write(&manifest, &updated_cargo)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;

    // Update axvora.toml: remove services.<name> only.
    let mut config_doc = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    if let Some(services) = config_doc.get_mut("services").and_then(Item::as_table_mut) {
        services.remove(name);
        if services.is_empty() {
            config_doc.remove("services");
        }
    }
    atomic_write(&config_path, &config_doc.to_string())
        .map_err(|error| format!("{}: {error}", config_path.display()))?;

    Ok(format!("Removed service `{name}`"))
}

pub(crate) fn add_workspace_member(source: &str, member: &str) -> Result<String, String> {
    let mut document =
        DocumentMut::from_str(source).map_err(|error| format!("invalid Cargo.toml: {error}"))?;
    let workspace = document
        .get_mut("workspace")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml has no [workspace] table".to_owned())?;
    let members = workspace
        .get_mut("members")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| "Cargo.toml workspace.members must be an array".to_owned())?;
    let member_str = member;
    let already = members.iter().any(|item| item.as_str() == Some(member_str));
    if already {
        return Ok(document.to_string());
    }
    // Respect globs like services/*
    let covered = members.iter().any(|item| {
        let Some(value) = item.as_str() else {
            return false;
        };
        if let Some(prefix) = value.strip_suffix("/*") {
            return member_str.starts_with(prefix) && member_str[prefix.len()..].starts_with('/');
        }
        if let Some(prefix) = value.strip_suffix('*') {
            return member_str.starts_with(prefix);
        }
        false
    });
    if !covered {
        members.push(member_str);
    }
    Ok(document.to_string())
}

pub(crate) fn remove_workspace_member(source: &str, member: &str) -> Result<String, String> {
    let mut document =
        DocumentMut::from_str(source).map_err(|error| format!("invalid Cargo.toml: {error}"))?;
    let workspace = document
        .get_mut("workspace")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml has no [workspace] table".to_owned())?;
    let members = workspace
        .get_mut("members")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| "Cargo.toml workspace.members must be an array".to_owned())?;
    let indexes = members
        .iter()
        .enumerate()
        .filter_map(|(index, item)| (item.as_str() == Some(member)).then_some(index))
        .collect::<Vec<_>>();
    for index in indexes.into_iter().rev() {
        members.remove(index);
    }
    Ok(document.to_string())
}
