use std::{fs, path::Path, str::FromStr};

use toml_edit::DocumentMut;

use super::{
    feature_ownership,
    manifest::{dependency_has_feature, enable_dependency_feature},
};
use crate::composition::{
    CompositionContract, CompositionPlan, CompositionScope, ManagedResourceScope, ModuleRecovery,
    PlannedFileChange, ProjectInspection, RecoveryAction, ResourceDrift, ResourceProvenance,
    ResourceSharing, observability_module, require_removable,
};

pub(crate) fn add_observability(manifest_path: &Path, remove: bool) -> Result<String, String> {
    let definition = observability_module();
    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;
    let inspection = ProjectInspection::inspect(manifest_path)?;
    let CompositionContract::Managed {
        facade_dependency, ..
    } = &inspection.contract
    else {
        let CompositionContract::Manual { instruction } = &inspection.contract else {
            return Err("unsupported composition contract".to_owned());
        };
        return Err(format!("{}: {instruction}", inspection.scope_description()));
    };
    let main_path = inspection.application.root.join("src/main.rs");
    let main_source = fs::read_to_string(&main_path)
        .map_err(|error| format!("{}: {error}", main_path.display()))?;
    let dependency = facade_dependency.replace('-', "_");
    if !remove && main_source.contains(definition.wiring_marker) {
        let unwired = unwire_logging(&main_source, &dependency)?;
        if wire_logging(&unwired, &dependency)? != main_source {
            return Err(
                "observability logging wiring has drifted; refusing an idempotent install"
                    .to_owned(),
            );
        }
        if !dependency_has_feature(&manifest, facade_dependency, definition.logging_feature)? {
            return Err(
                "observability logging wiring exists but its Cargo feature is missing; inspect the project before retrying"
                    .to_owned(),
            );
        }
        return Ok(
            "AXVORA structured logging is already configured and verified; no files changed."
                .to_owned(),
        );
    }
    let (main_output, message, recovery_action) = if remove {
        let output = unwire_logging(&main_source, &dependency)?;
        let owned = feature_ownership::read(
            &manifest,
            "add-observability",
            &[definition.facade_feature, definition.logging_feature],
        )?;
        let required = feature_ownership::read_required(
            &manifest,
            "add-observability",
            &[definition.facade_feature, definition.logging_feature],
        )?;
        let ownership_order = feature_ownership::operation_order(&manifest)?;
        let recovery_action = ModuleRecovery::ObservabilityRemove {
            facade_dependency: facade_dependency.clone(),
            owned_features: owned.clone(),
            required_features: required,
            ownership_order,
        };
        if owned.is_some() {
            let to_disable = feature_ownership::release(
                &mut manifest,
                "add-observability",
                &[definition.facade_feature, definition.logging_feature],
            )?
            .unwrap_or_default();
            for feature in to_disable {
                super::manifest::disable_dependency_feature(
                    &mut manifest,
                    facade_dependency,
                    &feature,
                )?;
            }
        }
        (
            output,
            "Removed AXVORA structured logging initialization.".to_owned(),
            recovery_action,
        )
    } else {
        let output = wire_logging(&main_source, &dependency)?;
        let mut owned = Vec::new();
        if enable_dependency_feature(&mut manifest, facade_dependency, definition.logging_feature)?
        {
            owned.push(definition.logging_feature.to_owned());
        }
        feature_ownership::record(
            &mut manifest,
            "add-observability",
            &owned,
            Some(&[definition.logging_feature]),
        )?;
        let recovery_action = ModuleRecovery::ObservabilityAdd {
            facade_dependency: facade_dependency.clone(),
            owned_features: owned,
        };
        (
            output,
            "Enabled AXVORA structured logging at process startup.".to_owned(),
            recovery_action,
        )
    };
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;
    let application = inspection.application;
    CompositionPlan {
        module_id: if remove {
            "observability.logging.remove"
        } else {
            definition.id
        }
        .to_owned(),
        scope: CompositionScope::Application(application.clone()),
        package_manifest: Some(manifest_path.to_path_buf()),
        git_snapshot: inspection.git_snapshot.clone(),
        changes: vec![
            PlannedFileChange::new(
                ManagedResourceScope {
                    application: application.clone(),
                    resource_id: "Cargo.toml".to_owned(),
                },
                manifest_path.to_path_buf(),
                manifest_source,
                manifest_output,
            ),
            PlannedFileChange::new(
                ManagedResourceScope {
                    application,
                    resource_id: "src/main.rs".to_owned(),
                },
                main_path,
                main_source,
                main_output,
            ),
        ],
        creates: Vec::new(),
        deletes: Vec::new(),
        recovery: Some(RecoveryAction::Module(recovery_action)),
    }
    .apply()?;
    Ok(message)
}

pub(crate) fn undo_observability_add(
    resource_id: &str,
    source: Option<String>,
    facade_dependency: &str,
    owned_features: &[String],
) -> Result<Option<String>, String> {
    match (resource_id, source) {
        ("src/main.rs", Some(source)) => unwire_logging(&source, facade_dependency).map(Some),
        ("Cargo.toml", Some(source)) => {
            let mut manifest = DocumentMut::from_str(&source)
                .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
            let added = feature_ownership::release(
                &mut manifest,
                "add-observability",
                &[
                    observability_module().facade_feature,
                    observability_module().logging_feature,
                ],
            )?
            .unwrap_or_else(|| owned_features.to_vec());
            for feature in &added {
                super::manifest::disable_dependency_feature(
                    &mut manifest,
                    facade_dependency,
                    feature,
                )?;
            }
            Ok(Some(manifest.to_string()))
        }
        (_, None) => Err(format!("observability recovery is missing `{resource_id}`")),
        _ => Err(format!(
            "unsupported observability recovery resource `{resource_id}`"
        )),
    }
}

pub(crate) fn undo_observability_remove(
    resource_id: &str,
    source: Option<String>,
    facade_dependency: &str,
    owned_features: Option<&[String]>,
    required_features: Option<&[String]>,
    ownership_order: Option<&[String]>,
) -> Result<Option<String>, String> {
    match (resource_id, source) {
        ("src/main.rs", Some(source)) => wire_logging(&source, facade_dependency).map(Some),
        ("Cargo.toml", Some(source)) => {
            let Some(owned_features) = owned_features else {
                return Ok(Some(source));
            };
            let mut manifest = DocumentMut::from_str(&source)
                .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
            for feature in owned_features {
                enable_dependency_feature(&mut manifest, facade_dependency, feature)?;
            }
            let required = required_features
                .map(|features| features.iter().map(String::as_str).collect::<Vec<_>>());
            feature_ownership::restore(
                &mut manifest,
                "add-observability",
                owned_features,
                required.as_deref(),
                ownership_order,
            )?;
            Ok(Some(manifest.to_string()))
        }
        (_, None) => Err(format!(
            "observability removal recovery is missing `{resource_id}`"
        )),
        _ => Err(format!(
            "unsupported observability removal recovery resource `{resource_id}`"
        )),
    }
}

fn wire_logging(source: &str, dependency: &str) -> Result<String, String> {
    let definition = observability_module();
    if source.contains(definition.wiring_marker) {
        return Err("observability logging is already wired or ambiguous".to_owned());
    }
    let entry = "async fn main() -> Result<(), Box<dyn std::error::Error>> {\n";
    if source.matches(entry).count() != 1 {
        return Err("src/main.rs no longer has the supported async main entry".to_owned());
    }
    let line = logging_line(dependency, definition.wiring_marker);
    Ok(source.replacen(entry, &format!("{entry}{line}\n"), 1))
}

fn unwire_logging(source: &str, dependency: &str) -> Result<String, String> {
    let definition = observability_module();
    let marker = format!("// {}", definition.wiring_marker);
    let matches = source.matches(&marker).count();
    let line = source
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_default();
    let expected = logging_line(dependency, definition.wiring_marker);
    let drift = if matches == 1 && line == expected {
        ResourceDrift::InSync
    } else if matches == 0 {
        ResourceDrift::Missing
    } else {
        ResourceDrift::Modified
    };
    require_removable(
        definition.id,
        &ResourceProvenance::ManagedBy {
            module_id: definition.id.to_owned(),
        },
        &ResourceSharing::Exclusive,
        drift,
    )?;
    let output = source.replacen(&format!("{line}\n"), "", 1);
    if output == source {
        return Err("observability logging line is not terminated by a newline".to_owned());
    }
    Ok(output)
}

fn logging_line(dependency: &str, marker: &str) -> String {
    format!(
        "    {dependency}::observability::logging::init_logging(&{dependency}::observability::logging::LogConfig::new({dependency}::observability::logging::LogLevel::Info))?; // {marker}"
    )
}
