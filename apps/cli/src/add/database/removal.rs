use std::{collections::BTreeSet, fs, path::Path, str::FromStr};

use axvora_db::DatabaseId;
use toml_edit::{DocumentMut, Item};

use crate::composition::{
    CompositionPlan, CompositionScope, ManagedResourceScope, PlannedFileChange, ProjectInspection,
    ResourceProvenance, ResourceSharing, database_module, inspect_marker, owned_service_references,
    require_removable,
};

/// Removes one configured database instance while preserving shared Cargo and
/// source registrations. Persistent database contents are never touched.
pub(crate) fn remove_database(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
) -> Result<String, String> {
    let _id = DatabaseId::new(name)
        .map_err(|error| format!("invalid database name `{name}`: {error}"))?;
    let inspection = ProjectInspection::inspect(manifest_path)?;
    let config_source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let mut config = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    let databases = config
        .get("databases")
        .and_then(Item::as_table)
        .ok_or_else(|| "no configured databases were found".to_owned())?;
    let database = databases
        .get(name)
        .and_then(Item::as_table)
        .ok_or_else(|| format!("database `{name}` is not configured as a table"))?;
    let (provenance, drift) = inspect_marker(database);
    let module_id = match &provenance {
        ResourceProvenance::ManagedBy { module_id }
        | ResourceProvenance::AdoptedBy { module_id } => module_id,
        _ => {
            require_removable(
                "database.remove-instance",
                &provenance,
                &ResourceSharing::Exclusive,
                drift,
            )?;
            return Err(format!("database `{name}` has no AXVORA ownership record"));
        }
    };
    let provider = module_id
        .strip_prefix("database.")
        .ok_or_else(|| format!("database `{name}` has an invalid ownership record"))?;
    if database_module(provider).is_none() {
        return Err(format!(
            "database `{name}` ownership names unsupported provider `{provider}`"
        ));
    }
    require_removable(module_id, &provenance, &ResourceSharing::Exclusive, drift)?;

    let mut references = BTreeSet::new();
    let mut reference_count = 0;
    if let Some(services) = config.get("services") {
        let services = services
            .as_table()
            .ok_or_else(|| "[services] must be a table".to_owned())?;
        for (service_name, service) in services {
            let Some(settings) = service.as_table() else {
                return Err(format!("service `{service_name}` must be a table"));
            };
            if let Some(databases) = settings.get("databases") {
                let Some(databases) = databases.as_array() else {
                    return Err(format!(
                        "service `{service_name}` databases must be an array"
                    ));
                };
                if databases
                    .iter()
                    .any(|configured| configured.as_str().is_none())
                {
                    return Err(format!(
                        "service `{service_name}` databases must contain only string identifiers"
                    ));
                }
                let count = databases
                    .iter()
                    .filter(|configured| configured.as_str() == Some(name))
                    .count();
                if count > 0 {
                    references.insert(service_name.to_owned());
                    reference_count += count;
                }
            }
        }
    }
    if reference_count > 1 {
        require_removable(
            module_id,
            &provenance,
            &ResourceSharing::Shared {
                required_by: references,
            },
            drift,
        )?;
        return Err(format!(
            "database `{name}` still has shared service references"
        ));
    }
    if reference_count == 1 {
        let owned_references = owned_service_references(database)?;
        let service = references
            .iter()
            .next()
            .ok_or_else(|| format!("database `{name}` service reference is ambiguous"))?;
        if !owned_references.contains(service) {
            return Err(format!(
                "service reference to database `{name}` was not added by AXVORA; detach it explicitly before removing the instance"
            ));
        }
    }

    let databases = config
        .get_mut("databases")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "no configured databases were found".to_owned())?;
    if databases.remove(name).is_none() {
        return Err(format!("database `{name}` is not configured"));
    }
    if reference_count == 1
        && let Some(services) = config.get_mut("services")
    {
        let services = services
            .as_table_mut()
            .ok_or_else(|| "[services] must be a table".to_owned())?;
        for (service_name, service) in services.iter_mut() {
            let Some(settings) = service.as_table_mut() else {
                return Err(format!("service `{service_name}` must be a table"));
            };
            if let Some(databases) = settings.get_mut("databases") {
                let Some(databases) = databases.as_array_mut() else {
                    return Err(format!(
                        "service `{service_name}` databases must be an array"
                    ));
                };
                if databases
                    .iter()
                    .any(|configured| configured.as_str().is_none())
                {
                    return Err(format!(
                        "service `{service_name}` databases must contain only string identifiers"
                    ));
                }
                let index = databases
                    .iter()
                    .position(|configured| configured.as_str() == Some(name))
                    .ok_or_else(|| {
                        format!(
                            "service `{service_name}` database reference changed during removal"
                        )
                    })?;
                let reference = databases.get(index).ok_or_else(|| {
                    format!("service `{service_name}` database reference changed during removal")
                })?;
                let has_comment = [reference.decor().prefix(), reference.decor().suffix()]
                    .into_iter()
                    .flatten()
                    .filter_map(toml_edit::RawString::as_str)
                    .any(|decor| decor.contains('#'));
                if has_comment {
                    return Err(format!(
                        "service `{service_name}` database reference has a developer comment; remove it manually before removing database `{name}`"
                    ));
                }
                databases.remove(index);
            }
        }
    }
    let config_output = config.to_string();
    if !config_output.contains("${") {
        axvora_host::ApplicationConfig::parse(&config_output)
            .map_err(|error| format!("resulting axvora.toml is invalid: {error}"))?;
    }
    CompositionPlan {
        module_id: "database.remove-instance".to_owned(),
        scope: CompositionScope::Application(inspection.application.clone()),
        package_manifest: None,
        git_snapshot: inspection.git_snapshot.clone(),
        recovery: None,
        creates: Vec::new(),
        deletes: Vec::new(),
        changes: vec![PlannedFileChange::new(
            ManagedResourceScope {
                application: inspection.application,
                resource_id: "axvora.toml".to_owned(),
            },
            config_path.to_path_buf(),
            config_source,
            config_output,
        )],
    }
    .apply()?;
    Ok(format!(
        "Removed database `{name}` from application configuration. Provider features and source registrations were preserved; database contents were not touched."
    ))
}
