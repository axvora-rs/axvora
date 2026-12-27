use std::{fs, path::Path, str::FromStr};

use toml_edit::{DocumentMut, Item};

use crate::composition::{
    CompositionPlan, CompositionScope, ManagedResourceScope, ModuleRecovery, PlannedFileChange,
    ProjectInspection, database_module,
};

use super::{ownership, provider_validation, wiring};
use crate::add::{
    feature_ownership, manifest::disable_dependency_feature, restore_dependency_shape,
};

const DATABASE_FEATURES: [&str; 3] = [
    "sqlite-migrations",
    "postgres-migrations",
    "mysql-migrations",
];

pub(crate) struct ProviderRemovalUndo<'a> {
    pub provider: &'a str,
    pub facade_dependency: &'a str,
    pub ownership_baseline: &'a crate::composition::CargoFeatureBaseline,
    pub registration_added: bool,
    pub import_added: bool,
    pub owned_features: &'a [String],
    pub required_features: &'a [String],
    pub ownership_order: Option<&'a [String]>,
}

pub(crate) fn remove_database_provider(
    config_path: &Path,
    manifest_path: &Path,
    provider: &str,
) -> Result<String, String> {
    let Some((plan, message)) =
        prepare_database_provider_removal(config_path, manifest_path, provider)?
    else {
        return Ok(format!(
            "The `{provider}` provider integration is already absent; no project files changed."
        ));
    };
    plan.apply()?;
    Ok(message)
}

fn prepare_database_provider_removal(
    config_path: &Path,
    manifest_path: &Path,
    provider: &str,
) -> Result<Option<(CompositionPlan, String)>, String> {
    let module = database_module(provider)
        .ok_or_else(|| format!("unsupported database provider `{provider}`"))?;
    let inspection = ProjectInspection::inspect(manifest_path)?;
    let (source_path, facade_dependency) = match &inspection.contract {
        crate::composition::CompositionContract::Managed {
            library,
            facade_dependency,
        } => (library.clone(), facade_dependency.clone()),
        crate::composition::CompositionContract::Manual { instruction } => {
            return Err(format!("{}: {instruction}", inspection.scope_description()));
        }
    };
    provider_validation::ensure_provider_has_no_instances(config_path, provider)?;

    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;
    let Some(ownership) = ownership::inspect(&manifest, provider)? else {
        let source = fs::read_to_string(&source_path)
            .map_err(|error| format!("{}: {error}", source_path.display()))?;
        if wiring::provider_registration_exists(&source, provider)? {
            return Err(format!(
                "database provider `{provider}` has no AXVORA ownership record; remove its source registration manually after reviewing it"
            ));
        }
        let operation = ownership::feature_operation(provider);
        if feature_ownership::read(&manifest, &operation, &DATABASE_FEATURES)?.is_some() {
            return Err(format!(
                "database provider `{provider}` feature ownership remains without provider ownership; inspect Cargo.toml before removal"
            ));
        }
        return Ok(None);
    };
    if !ownership.registration_added {
        return Err(format!(
            "database provider `{provider}` registration was pre-existing and is developer-owned; remove it manually after reviewing its Cargo feature"
        ));
    }

    let operation = ownership::feature_operation(provider);
    let owned_features = feature_ownership::read(&manifest, &operation, &DATABASE_FEATURES)?
        .ok_or_else(|| {
            format!(
                "database provider `{provider}` feature ownership is missing; inspect Cargo.toml before removal"
            )
        })?;
    let required_features = feature_ownership::read_required(
        &manifest,
        &operation,
        &DATABASE_FEATURES,
    )?
    .ok_or_else(|| {
        format!(
            "database provider `{provider}` feature requirements are ambiguous; inspect Cargo.toml before removal"
        )
    })?;
    if required_features != [module.migration_feature] {
        return Err(format!(
            "database provider `{provider}` feature ownership changed; inspect Cargo.toml before removal"
        ));
    }
    let ownership_order = feature_ownership::operation_order(&manifest)?;
    let source_original = fs::read_to_string(&source_path)
        .map_err(|error| format!("{}: {error}", source_path.display()))?;
    let source_output = wiring::remove_database_provider_for(
        &source_original,
        provider,
        &facade_dependency,
        true,
        ownership.import_added,
    )?;

    let disabled = feature_ownership::release(&mut manifest, &operation, &DATABASE_FEATURES)?
        .ok_or_else(|| {
            format!("database provider `{provider}` feature ownership changed during removal")
        })?;
    for feature in &disabled {
        disable_dependency_feature(&mut manifest, &facade_dependency, feature)?;
    }
    let removed = ownership::remove(&mut manifest, provider)?.ok_or_else(|| {
        format!("database provider `{provider}` ownership changed during removal")
    })?;
    let last_provider = removed.1;
    if last_provider && dependency_features_empty(&manifest, &facade_dependency)? {
        restore_dependency_shape(&mut manifest, &facade_dependency, &ownership.baseline)?;
    }
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    let plan = CompositionPlan {
        module_id: format!("database-provider.remove-{provider}"),
        scope: CompositionScope::Application(inspection.application.clone()),
        package_manifest: Some(manifest_path.to_path_buf()),
        git_snapshot: inspection.git_snapshot.clone(),
        recovery: Some(
            ModuleRecovery::DatabaseProviderRemove {
                provider: provider.to_owned(),
                facade_dependency: facade_dependency.clone(),
                ownership_baseline: ownership.baseline.clone(),
                registration_added: ownership.registration_added,
                import_added: ownership.import_added,
                owned_features,
                required_features,
                ownership_order,
            }
            .into(),
        ),
        creates: Vec::new(),
        deletes: Vec::new(),
        changes: vec![
            PlannedFileChange::new(
                ManagedResourceScope {
                    application: inspection.application.clone(),
                    resource_id: "Cargo.toml".to_owned(),
                },
                manifest_path.to_path_buf(),
                manifest_source,
                manifest_output,
            ),
            PlannedFileChange::new(
                ManagedResourceScope {
                    application: inspection.application,
                    resource_id: "src/lib.rs".to_owned(),
                },
                source_path,
                source_original,
                source_output,
            ),
        ],
    };
    let message = format!(
        "Removed AXVORA's `{provider}` provider integration. Database instances must be removed first; persistent database contents were not touched."
    );
    Ok(Some((plan, message)))
}

fn dependency_features_empty(
    document: &DocumentMut,
    dependency_name: &str,
) -> Result<bool, String> {
    let dependency = document
        .get("dependencies")
        .and_then(Item::as_table)
        .and_then(|dependencies| dependencies.get(dependency_name))
        .ok_or_else(|| format!("Cargo.toml does not declare `{dependency_name}`"))?;
    let features = match dependency {
        Item::Value(toml_edit::Value::InlineTable(table)) => {
            table.get("features").and_then(toml_edit::Value::as_array)
        }
        Item::Table(table) => table.get("features").and_then(Item::as_array),
        Item::Value(toml_edit::Value::String(_)) => return Ok(true),
        _ => return Err(format!("unsupported `{dependency_name}` dependency form")),
    };
    Ok(features.is_none_or(|features| features.is_empty()))
}

pub(crate) fn undo_database_provider_remove(
    resource_id: &str,
    source: &str,
    recovery: ProviderRemovalUndo<'_>,
) -> Result<String, String> {
    let ProviderRemovalUndo {
        provider,
        facade_dependency,
        ownership_baseline,
        registration_added,
        import_added,
        owned_features,
        required_features,
        ownership_order,
    } = recovery;
    match resource_id {
        "Cargo.toml" => {
            let mut document = DocumentMut::from_str(source)
                .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
            let operation = ownership::feature_operation(provider);
            ownership::record_install(
                &mut document,
                provider,
                ownership_baseline,
                registration_added,
                import_added,
            )?;
            feature_ownership::restore(
                &mut document,
                &operation,
                owned_features,
                Some(
                    &required_features
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                ),
                ownership_order,
            )?;
            for feature in owned_features {
                crate::add::manifest::enable_dependency_feature(
                    &mut document,
                    facade_dependency,
                    feature,
                )?;
            }
            Ok(document.to_string())
        }
        "src/lib.rs" => wiring::wire_database_provider_for(source, provider, facade_dependency),
        _ => Err(format!(
            "unsupported managed resource `{resource_id}` in provider-removal journal"
        )),
    }
}
