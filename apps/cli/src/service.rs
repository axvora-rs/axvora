use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use axvora_core::{ServiceDescriptor, ServiceId};
use toml_edit::{DocumentMut, Item, Table, value};

use super::file_ops::{atomic_write, write_new_file};

mod compose;
mod manifests;
pub(crate) use compose::{AppService, compose, compose_topology};
pub(super) use manifests::{service_manifests, service_manifests_at};
pub(super) use remove::add_workspace_member;
use remove::configured_service_enabled;
pub(super) use remove::remove_service;

pub(super) fn set_service_enabled(
    file: &Path,
    name: &str,
    enabled: bool,
    descriptors: &[ServiceDescriptor],
) -> Result<(), String> {
    if !descriptors
        .iter()
        .any(|descriptor| descriptor.id.as_str() == name)
    {
        return Err(format!("unknown service `{name}`"));
    }
    let source =
        fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let mut document = DocumentMut::from_str(&source)
        .map_err(|error| format!("{}: invalid TOML: {error}", file.display()))?;
    let mut enabled_map = std::collections::BTreeMap::new();
    for d in descriptors {
        let is_enabled = configured_service_enabled(&document, d.id.as_str())?;
        enabled_map.insert(d.id.as_str().to_owned(), is_enabled);
    }
    enabled_map.insert(name.to_owned(), enabled);

    // Validate required dependencies with the proposed state.
    for d in descriptors {
        if !enabled_map.get(d.id.as_str()).copied().unwrap_or(true) {
            continue;
        }
        for dep in &d.dependencies {
            if !dep.optional {
                match enabled_map.get(dep.service.as_str()).copied() {
                    Some(true) => {}
                    Some(false) => {
                        return Err(format!(
                            "service `{}` requires service `{}`; enable it or disable `{}` first",
                            d.id.as_str(),
                            dep.service.as_str(),
                            d.id.as_str()
                        ));
                    }
                    None => {
                        return Err(format!(
                            "service `{}` requires missing service `{}`",
                            d.id.as_str(),
                            dep.service.as_str()
                        ));
                    }
                }
            }
        }
    }

    if enabled {
        let active_descriptors = descriptors
            .iter()
            .filter(|descriptor| {
                enabled_map
                    .get(descriptor.id.as_str())
                    .copied()
                    .unwrap_or(true)
            })
            .cloned()
            .collect::<Vec<_>>();
        // The CLI validates graph structure; the host resolves actual capabilities at startup.
        let declared_capabilities = active_descriptors
            .iter()
            .flat_map(|descriptor| descriptor.required_capabilities.iter().cloned())
            .collect::<BTreeSet<_>>();
        axvora_host::validate_service_graph(&active_descriptors, &declared_capabilities)
            .map_err(|error| format!("service graph is invalid: {error}"))?;
    }

    if !document.as_table().contains_key("services") {
        document["services"] = Item::Table(Table::new());
    }
    let services = document["services"]
        .as_table_mut()
        .ok_or_else(|| format!("{}: [services] must be a table", file.display()))?;
    if !services.contains_key(name) {
        let mut table = Table::new();
        table.insert("enabled", value(enabled));
        services.insert(name, Item::Table(table));
    } else {
        let settings = services[name]
            .as_table_mut()
            .ok_or_else(|| format!("{}: [services.{name}] must be a table", file.display()))?;
        settings.insert("enabled", value(enabled));
    }
    atomic_write(file, &document.to_string())
        .map_err(|error| format!("{}: {error}", file.display()))
}

mod remove;
pub(super) fn validate_service_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("service name is required".to_owned());
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("service name is required".to_owned());
    };
    if !(first.is_ascii_lowercase() || first == '_') {
        return Err("service name must start with a lowercase letter or underscore".to_owned());
    }
    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-') {
        return Err(
            "service name may contain only lowercase letters, digits, underscores, and hyphens"
                .to_owned(),
        );
    }
    ServiceId::new(name.to_owned()).map_err(|error| error.to_string())?;
    Ok(())
}

fn service_struct_name(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

pub(super) fn register_service(source: &str, name: &str) -> Result<String, String> {
    let mut document =
        DocumentMut::from_str(source).map_err(|error| format!("invalid axvora.toml: {error}"))?;
    if !document.as_table().contains_key("services") {
        document["services"] = Item::Table(Table::new());
    }
    let services = document["services"]
        .as_table_mut()
        .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
    if services.contains_key(name) {
        return Ok(document.to_string());
    }
    let mut settings = Table::new();
    settings.insert("enabled", value(true));
    services.insert(name, Item::Table(settings));
    Ok(document.to_string())
}

pub(super) fn scaffold_service(root: &Path, name: &str) -> Result<PathBuf, String> {
    validate_service_name(name)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let cargo_manifest = root.join("Cargo.toml");
    let cargo_source = fs::read_to_string(&cargo_manifest)
        .map_err(|error| format!("{}: {error}", cargo_manifest.display()))?;
    let updated_cargo = add_workspace_member(&cargo_source, &format!("services/{name}"))?;

    let config_path = root.join("axvora.toml");
    let config_source = match fs::read_to_string(&config_path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", config_path.display())),
    };
    let config_existed = !config_source.trim().is_empty();
    if config_existed {
        axvora_host::ApplicationConfig::parse_for_profile(&config_source, None)
            .map_err(|error| format!("{}: {error}", config_path.display()))?;
    }
    let updated_config = register_service(&config_source, name)?;
    if config_existed {
        axvora_host::ApplicationConfig::parse_for_profile(&updated_config, None)
            .map_err(|error| format!("{}: {error}", config_path.display()))?;
    }

    let services_root = root.join("services");
    match fs::symlink_metadata(&services_root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(format!(
                "refusing unsafe services directory: {}",
                services_root.display()
            ));
        }
        Ok(_) | Err(_) => {}
    }
    let service_dir = services_root.join(name);
    if service_dir.exists() {
        return Err(format!(
            "service directory already exists: {}",
            service_dir.display()
        ));
    }

    let struct_name = service_struct_name(name);
    let manifest =
        format!("id = \"{name}\"\nversion = \"0.1.0\"\n\n[routes.default]\npath = \"/{name}\"\n");
    let cargo_toml = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\naxvora = {{ workspace = true }}\n"
    );
    let lib_rs = format!(
        "use axvora::prelude::*;\n\npub struct {struct_name}Service;\n\nimpl {struct_name}Service {{\n    pub fn descriptor() -> ServiceDescriptor {{\n        ServiceDescriptor::new(ServiceId::new(\"{name}\").expect(\"valid service id\"), env!(\"CARGO_PKG_VERSION\"))\n    }}\n}}\n"
    );

    atomic_write(&cargo_manifest, &updated_cargo)
        .map_err(|error| format!("{}: {error}", cargo_manifest.display()))?;
    atomic_write(&config_path, &updated_config)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;

    fs::create_dir_all(service_dir.join("src"))
        .map_err(|error| format!("{}: {error}", service_dir.display()))?;
    write_new_file(&service_dir.join("service.toml"), &manifest)?;
    write_new_file(&service_dir.join("Cargo.toml"), &cargo_toml)?;
    write_new_file(&service_dir.join("src/lib.rs"), &lib_rs)?;
    Ok(service_dir)
}
