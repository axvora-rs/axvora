mod attachment;
mod ownership;
mod provider_removal;
mod provider_validation;
mod removal;
mod wiring;

use std::{fs, path::Path, str::FromStr};

use axvora_db::DatabaseId;
use toml_edit::{DocumentMut, Item, Table, value};

use super::manifest::enable_dependency_feature;
use crate::composition::{
    CargoFeatureBaseline, CompositionContract, CompositionPlan, CompositionScope,
    DatabaseAddRecovery, ManagedResourceScope, PlannedFileChange, ProjectInspection,
    ProviderInstanceScope, ProviderScope, RecoveryAction, ResourceDrift, ResourceProvenance,
    database_module, inspect_marker, mark_adopted, mark_managed, record_owned_service_reference,
    resolve_database_provider,
};

pub(crate) use provider_removal::ProviderRemovalUndo;
pub(crate) use provider_removal::remove_database_provider;
pub(crate) use provider_removal::undo_database_provider_remove;
pub(crate) use removal::remove_database;
pub(crate) use wiring::undo_database_provider;
#[cfg(test)]
pub(crate) use wiring::wire_database_provider;
pub fn add_database(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
) -> Result<String, String> {
    add_database_with_adoption(
        config_path,
        manifest_path,
        name,
        provider,
        url,
        service,
        false,
    )
}

pub(crate) fn add_database_with_adoption(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
    adopt_existing: bool,
) -> Result<String, String> {
    let (plan, message) = prepare_database_with_adoption(
        config_path,
        manifest_path,
        name,
        provider,
        url,
        service,
        adopt_existing,
    )?;
    plan.apply()?;
    Ok(message)
}

pub fn plan_database(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
) -> Result<String, String> {
    plan_database_with_adoption(
        config_path,
        manifest_path,
        name,
        provider,
        url,
        service,
        false,
    )
}

pub(crate) fn plan_database_with_adoption(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
    adopt_existing: bool,
) -> Result<String, String> {
    let (plan, message) = prepare_database_with_adoption(
        config_path,
        manifest_path,
        name,
        provider,
        url,
        service,
        adopt_existing,
    )?;
    Ok(format!("{}\n{message}", plan.summary()))
}

#[cfg(test)]
pub(super) fn prepare_database(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
) -> Result<(CompositionPlan, String), String> {
    prepare_database_with_adoption(
        config_path,
        manifest_path,
        name,
        provider,
        url,
        service,
        false,
    )
}

fn prepare_database_with_adoption(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
    adopt_existing: bool,
) -> Result<(CompositionPlan, String), String> {
    let id = DatabaseId::new(name)
        .map_err(|error| format!("invalid database name `{name}`: {error}"))?;
    let url = url
        .map(str::to_owned)
        .unwrap_or_else(|| "sqlite://workbench.db?mode=rwc".to_owned());
    let provider = resolve_database_provider(&id, &url, provider)?;
    let inspection = ProjectInspection::inspect(manifest_path)?;
    let (source_path, facade_dependency) = match &inspection.contract {
        CompositionContract::Managed {
            library,
            facade_dependency,
        } => (library.clone(), facade_dependency.clone()),
        CompositionContract::Manual { instruction } => {
            return Err(format!("{}: {instruction}", inspection.scope_description()));
        }
    };
    let module =
        database_module(&provider).ok_or_else(|| format!("unsupported provider `{provider}`"))?;
    let module_id = format!("database.{}", module.id);

    let config_source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let mut config = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    let database_table_added = !config.as_table().contains_key("databases");
    let existing_database = config
        .get("databases")
        .and_then(Item::as_table)
        .and_then(|databases| databases.get(name));
    let database_added = existing_database.is_none();
    let mut ownership_marker_added = false;
    if let Some(existing_database) = existing_database {
        let Some(database) = existing_database.as_table() else {
            return Err(format!(
                "database `{name}` has an invalid configuration entry"
            ));
        };
        let (provenance, drift) = inspect_marker(database);
        let existing_url = database
            .get("url")
            .and_then(Item::as_str)
            .ok_or_else(|| format!("database `{name}` has an invalid URL"))?;
        if existing_url != url {
            return Err(format!(
                "database `{name}` is already configured with a different URL; inspect the configuration before changing it"
            ));
        }
        match provenance {
            ResourceProvenance::ManagedBy {
                module_id: ref owner,
            }
            | ResourceProvenance::AdoptedBy {
                module_id: ref owner,
            } if owner == &module_id => {
                if matches!(drift, ResourceDrift::Unknown | ResourceDrift::Conflicting) {
                    return Err(format!(
                        "database `{name}` ownership marker is ambiguous; inspect the configuration before proceeding"
                    ));
                }
            }
            ResourceProvenance::PreExistingExternal if adopt_existing => {
                let database = config
                    .get_mut("databases")
                    .and_then(Item::as_table_mut)
                    .and_then(|databases| databases.get_mut(name))
                    .and_then(Item::as_table_mut)
                    .ok_or_else(|| format!("database `{name}` changed during adoption"))?;
                mark_adopted(database, &module_id);
                ownership_marker_added = true;
            }
            ResourceProvenance::PreExistingExternal => {
                return Err(format!(
                    "database `{name}` is pre-existing and has no AXVORA ownership record; rerun with --adopt-existing to explicitly transfer ownership"
                ));
            }
            _ => {
                return Err(format!(
                    "database `{name}` ownership or content is modified, conflicting, or belongs to another module; inspect it before proceeding"
                ));
            }
        }
    } else {
        if config
            .get("databases")
            .and_then(Item::as_table)
            .is_some_and(|databases| databases.contains_key(name))
        {
            return Err(format!(
                "database `{name}` has an invalid configuration entry"
            ));
        }
        if !config.as_table().contains_key("databases") {
            config["databases"] = Item::Table(Table::new());
        }
        let databases = config["databases"]
            .as_table_mut()
            .ok_or_else(|| "[databases] must be a table".to_owned())?;
        let mut database = Table::new();
        database.insert("url", value(url.clone()));
        mark_managed(&mut database, &module_id);
        databases.insert(name, Item::Table(database));
    }

    let (attached, service_reference_added, service_database_list_added) =
        attachment::attach_database(&mut config, &inspection.application, name, service)?;
    if service_reference_added {
        let database = config
            .get_mut("databases")
            .and_then(Item::as_table_mut)
            .and_then(|databases| databases.get_mut(name))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| {
                format!("database `{name}` changed while recording service ownership")
            })?;
        let attached = attached
            .as_ref()
            .ok_or_else(|| "database service attachment was not recorded".to_owned())?;
        record_owned_service_reference(database, &attached.service_id)?;
    }
    let config_output = config.to_string();
    if !config_output.contains("${") {
        axvora_host::ApplicationConfig::parse(&config_output)
            .map_err(|error| format!("resulting axvora.toml is invalid: {error}"))?;
    }

    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;
    let provider_ownership = ownership::inspect(&manifest, &provider)?;
    let dependency_before = manifest
        .get("dependencies")
        .and_then(Item::as_table)
        .and_then(|dependencies| dependencies.get(&facade_dependency))
        .ok_or_else(|| format!("Cargo.toml does not declare `{facade_dependency}`"))?;
    let cargo_feature_baseline = CargoFeatureBaseline {
        dependency_was_string: matches!(
            dependency_before,
            Item::Value(value) if value.is_str()
        ),
        features_field_existed: dependency_before
            .as_inline_table()
            .is_some_and(|dependency| dependency.contains_key("features"))
            || dependency_before
                .as_table()
                .is_some_and(|dependency| dependency.contains_key("features")),
    };
    let feature_added =
        enable_dependency_feature(&mut manifest, &facade_dependency, module.migration_feature)?;

    crate::file_ops::ensure_regular_file(&source_path)?;
    let source_original = fs::read_to_string(&source_path)
        .map_err(|error| format!("{}: {error}", source_path.display()))?;
    let source_output =
        wiring::wire_database_provider_for(&source_original, &provider, &facade_dependency)?;
    let provider_registration_added =
        !wiring::provider_registration_exists(&source_original, &provider)?;
    let database_import_added =
        !wiring::database_import_exists(&source_original, &facade_dependency)?;
    if provider_ownership.is_none() {
        ownership::record_install(
            &mut manifest,
            &provider,
            &cargo_feature_baseline,
            provider_registration_added,
            database_import_added,
        )?;
        let operation = ownership::feature_operation(&provider);
        let added_features = if feature_added {
            vec![module.migration_feature.to_owned()]
        } else {
            Vec::new()
        };
        super::feature_ownership::record(
            &mut manifest,
            &operation,
            &added_features,
            Some(&[module.migration_feature]),
        )?;
    }
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    let mut changes = vec![
        PlannedFileChange::new(
            ManagedResourceScope {
                application: inspection.application.clone(),
                resource_id: "axvora.toml".to_owned(),
            },
            config_path.to_path_buf(),
            config_source,
            config_output,
        ),
        PlannedFileChange::new(
            ManagedResourceScope {
                application: inspection.application.clone(),
                resource_id: "Cargo.toml".to_owned(),
            },
            manifest_path.to_path_buf(),
            manifest_source,
            manifest_output,
        ),
    ];
    if source_output != source_original {
        changes.push(PlannedFileChange::new(
            ManagedResourceScope {
                application: inspection.application.clone(),
                resource_id: "src/lib.rs".to_owned(),
            },
            source_path,
            source_original,
            source_output,
        ));
    }
    let plan = CompositionPlan {
        module_id: format!("database.{provider}"),
        scope: CompositionScope::ProviderInstance(ProviderInstanceScope {
            provider: ProviderScope {
                application: inspection.application.clone(),
                provider_id: provider.clone(),
            },
            instance_id: name.to_owned(),
        }),
        package_manifest: Some(manifest_path.to_path_buf()),
        git_snapshot: inspection.git_snapshot.clone(),
        changes,
        creates: Vec::new(),
        deletes: Vec::new(),
        recovery: Some(RecoveryAction::DatabaseAdd(DatabaseAddRecovery {
            database_name: name.to_owned(),
            provider: provider.clone(),
            facade_dependency,
            service: attached.as_ref().map(|service| service.service_id.clone()),
            database_added,
            ownership_marker_added,
            database_table_added,
            service_reference_added,
            service_database_list_added,
            feature_added,
            cargo_feature_baseline: Some(cargo_feature_baseline),
            provider_registration_added,
            database_import_added,
        })),
    };

    let message = match attached {
        Some(service) => format!(
            "Configured database `{name}` ({provider}) and attached it to service `{}`.",
            service.service_id
        ),
        None => format!(
            "Configured database `{name}` ({provider}); no single enabled service was selected."
        ),
    };
    Ok((plan, message))
}
