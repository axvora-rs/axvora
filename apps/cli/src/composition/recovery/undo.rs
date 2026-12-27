use std::str::FromStr;

use toml_edit::{DocumentMut, Item};

use super::super::{clear_marker, clear_owned_service_reference};
use super::{DatabaseAddRecovery, ModuleRecovery, RecoveryAction};
use crate::add::{
    disable_dependency_feature, restore_dependency_shape, undo_auth_add, undo_auth_remove,
    undo_database_provider, undo_database_provider_remove, undo_observability_add,
    undo_observability_remove,
};

pub(super) fn resource(
    resource_id: &str,
    source: Option<String>,
    action: &RecoveryAction,
) -> Result<Option<String>, String> {
    match action {
        RecoveryAction::DatabaseAdd(action) => source
            .as_deref()
            .ok_or_else(|| format!("database recovery is missing `{resource_id}`"))
            .and_then(|source| resource_database(resource_id, source, action))
            .map(Some),
        RecoveryAction::Module(ModuleRecovery::AuthenticationAdd { owned_features }) => {
            undo_auth_add(resource_id, source, owned_features)
        }
        RecoveryAction::Module(ModuleRecovery::AuthenticationRemove {
            owned_features,
            required_features,
            ownership_order,
        }) => undo_auth_remove(
            resource_id,
            source,
            owned_features.as_deref(),
            required_features.as_deref(),
            ownership_order.as_deref(),
        ),
        RecoveryAction::Module(ModuleRecovery::ObservabilityAdd {
            facade_dependency,
            owned_features,
        }) => undo_observability_add(resource_id, source, facade_dependency, owned_features),
        RecoveryAction::Module(ModuleRecovery::ObservabilityRemove {
            facade_dependency,
            owned_features,
            required_features,
            ownership_order,
        }) => undo_observability_remove(
            resource_id,
            source,
            facade_dependency,
            owned_features.as_deref(),
            required_features.as_deref(),
            ownership_order.as_deref(),
        ),
        RecoveryAction::Module(ModuleRecovery::DatabaseProviderRemove {
            provider,
            facade_dependency,
            ownership_baseline,
            registration_added,
            import_added,
            owned_features,
            required_features,
            ownership_order,
        }) => source
            .as_deref()
            .ok_or_else(|| format!("provider-removal recovery is missing `{resource_id}`"))
            .and_then(|source| {
                undo_database_provider_remove(
                    resource_id,
                    source,
                    crate::add::ProviderRemovalUndo {
                        provider,
                        facade_dependency,
                        ownership_baseline,
                        registration_added: *registration_added,
                        import_added: *import_added,
                        owned_features,
                        required_features,
                        ownership_order: ownership_order.as_deref(),
                    },
                )
            })
            .map(Some),
    }
}

fn resource_database(
    resource_id: &str,
    source: &str,
    action: &DatabaseAddRecovery,
) -> Result<String, String> {
    match resource_id {
        "axvora.toml" => undo_config(source, action),
        "Cargo.toml" => undo_manifest(source, action),
        "src/lib.rs" => undo_database_provider(source, action),
        _ => Err(format!(
            "unsupported managed resource `{resource_id}` in composition journal"
        )),
    }
}

fn undo_config(source: &str, action: &DatabaseAddRecovery) -> Result<String, String> {
    let mut document = DocumentMut::from_str(source)
        .map_err(|error| format!("journal-managed axvora.toml is invalid: {error}"))?;
    if action.database_added {
        let databases = document
            .get_mut("databases")
            .and_then(Item::as_table_mut)
            .ok_or("journal-managed [databases] table is missing")?;
        if databases.remove(&action.database_name).is_none() {
            return Err("journal-managed database entry is missing".to_owned());
        }
        if action.database_table_added && databases.is_empty() {
            document.as_table_mut().remove("databases");
        }
    }
    if action.ownership_marker_added && !action.database_added {
        let database = document
            .get_mut("databases")
            .and_then(Item::as_table_mut)
            .and_then(|databases| databases.get_mut(&action.database_name))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| {
                format!(
                    "journal-managed database `{}` is missing while restoring its ownership marker",
                    action.database_name
                )
            })?;
        clear_marker(database);
    }
    if action.service_reference_added && !action.database_added && !action.ownership_marker_added {
        let service = action
            .service
            .as_deref()
            .ok_or("journal-managed database service reference has no service identity")?;
        let database = document
            .get_mut("databases")
            .and_then(Item::as_table_mut)
            .and_then(|databases| databases.get_mut(&action.database_name))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| {
                format!(
                    "journal-managed database `{}` is missing while restoring its service ownership",
                    action.database_name
                )
            })?;
        clear_owned_service_reference(database, service)?;
    }
    if action.service_reference_added
        && let Some(service_name) = &action.service
    {
        let service = document
            .get_mut("services")
            .and_then(Item::as_table_mut)
            .and_then(|services| services.get_mut(service_name))
            .and_then(Item::as_table_mut)
            .ok_or_else(|| format!("journal-managed service `{service_name}` is missing"))?;
        if action.service_database_list_added {
            if service.remove("databases").is_none() {
                return Err(format!(
                    "journal-managed service `{service_name}` database list is missing"
                ));
            }
        } else {
            let databases = service
                .get_mut("databases")
                .and_then(Item::as_array_mut)
                .ok_or_else(|| {
                    format!("journal-managed service `{service_name}` database list is missing")
                })?;
            let index = databases
                .iter()
                .position(|configured| configured.as_str() == Some(&action.database_name))
                .ok_or_else(|| {
                    format!(
                        "journal-managed database reference in service `{service_name}` is missing"
                    )
                })?;
            databases.remove(index);
        }
    }
    Ok(document.to_string())
}

fn undo_manifest(source: &str, action: &DatabaseAddRecovery) -> Result<String, String> {
    if !action.feature_added {
        return Ok(source.to_owned());
    }
    let mut document = DocumentMut::from_str(source)
        .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
    let feature = format!("{}-migrations", action.provider);
    disable_dependency_feature(&mut document, &action.facade_dependency, &feature)?;
    if let Some(baseline) = &action.cargo_feature_baseline {
        restore_dependency_shape(&mut document, &action.facade_dependency, baseline)?;
    }
    Ok(document.to_string())
}
