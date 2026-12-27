use std::{fs, path::Path, str::FromStr};

use toml_edit::DocumentMut;

mod security_template;
use security_template::AUTH_MODULE;
mod wiring;
use wiring::{unwire_auth, wire_auth};

use super::feature_ownership;
use super::manifest::{dependency_has_feature, disable_feature, enable_feature};
use crate::composition::{
    CompositionContract, CompositionPlan, CompositionScope, GitSnapshot, ManagedResourceScope,
    ModuleRecovery, PlannedFileChange, PlannedFileCreate, PlannedFileDelete, ProjectInspection,
    RecoveryAction, ResourceDrift, ResourceProvenance, ResourceSharing, authentication_module,
    require_removable,
};
pub struct AuthOptions {
    pub(crate) jwt: bool,
    pub(crate) oidc: bool,
    pub(crate) session: bool,
    pub(crate) csrf: bool,
    pub(crate) remove: bool,
    pub(crate) allow_public_routes: bool,
}

pub(crate) fn undo_auth_add(
    resource_id: &str,
    source: Option<String>,
    owned_features: &[String],
) -> Result<Option<String>, String> {
    match (resource_id, source) {
        ("src/security.rs", Some(_)) => Ok(None),
        ("src/lib.rs", Some(source)) => unwire_auth(&source).map(Some),
        ("Cargo.toml", Some(source)) => {
            let mut manifest = DocumentMut::from_str(&source)
                .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
            let added = feature_ownership::release(
                &mut manifest,
                "add-auth",
                &authentication_module().managed_features,
            )?
            .unwrap_or_else(|| owned_features.to_vec());
            for feature in &added {
                disable_feature(&mut manifest, feature)?;
            }
            Ok(Some(manifest.to_string()))
        }
        (_, None) => Err(format!(
            "authentication recovery is missing `{resource_id}`"
        )),
        _ => Err(format!(
            "unsupported authentication recovery resource `{resource_id}`"
        )),
    }
}

pub(crate) fn undo_auth_remove(
    resource_id: &str,
    source: Option<String>,
    owned_features: Option<&[String]>,
    required_features: Option<&[String]>,
    ownership_order: Option<&[String]>,
) -> Result<Option<String>, String> {
    match (resource_id, source) {
        ("src/security.rs", None) => Ok(Some(AUTH_MODULE.to_owned())),
        ("src/lib.rs", Some(source)) => wire_auth(&source).map(Some),
        ("Cargo.toml", Some(source)) => {
            let Some(owned_features) = owned_features else {
                return Ok(Some(source));
            };
            let mut manifest = DocumentMut::from_str(&source)
                .map_err(|error| format!("journal-managed Cargo.toml is invalid: {error}"))?;
            for feature in owned_features {
                enable_feature(&mut manifest, feature)?;
            }
            let required = required_features
                .map(|features| features.iter().map(String::as_str).collect::<Vec<_>>());
            feature_ownership::restore(
                &mut manifest,
                "add-auth",
                owned_features,
                required.as_deref(),
                ownership_order,
            )?;
            Ok(Some(manifest.to_string()))
        }
        (_, None) => Err(format!(
            "authentication removal recovery is missing `{resource_id}`"
        )),
        _ => Err(format!(
            "unsupported authentication removal recovery resource `{resource_id}`"
        )),
    }
}
pub fn add_auth(
    config_path: &Path,
    manifest_path: &Path,
    options: &AuthOptions,
) -> Result<String, String> {
    let definition = authentication_module();
    let application_root = manifest_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let git_snapshot = GitSnapshot::capture(application_root)?;
    if !options.remove && (options.jwt || options.oidc || options.session || options.csrf) {
        return Err(
            "JWT, OIDC, cookie-session, and CSRF composition are not implemented by this command yet; no project files were changed"
                .to_owned(),
        );
    }
    let config_source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    toml::from_str::<toml::Value>(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    if !config_source.contains("${") {
        axvora_host::ApplicationConfig::parse(&config_source)
            .map_err(|error| format!("{}: {error}", config_path.display()))?;
    }

    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;

    let source_dir = manifest_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("src");
    let lib_path = source_dir.join("lib.rs");
    let security_path = manifest_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(definition.security_resource);
    let lib_source = fs::read_to_string(&lib_path)
        .map_err(|error| format!("{}: {error}", lib_path.display()))?;

    if options.remove {
        if !options.allow_public_routes {
            return Err(
                "removing the deny-by-default authentication layer can make every route public; review the routes and rerun with `--remove --allow-public-routes` to confirm"
                    .to_owned(),
            );
        }
        return remove_auth(
            manifest_path,
            &manifest_source,
            &mut manifest,
            &lib_path,
            &lib_source,
            &security_path,
            git_snapshot,
        );
    }

    if lib_source.contains(definition.module_marker) {
        return verify_existing_auth(&manifest, &lib_source, &security_path);
    }
    match fs::symlink_metadata(&security_path) {
        Ok(_) => {
            return Err(format!(
                "{} already exists; refusing to overwrite the developer-owned file",
                security_path.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", security_path.display())),
    }

    let lib_output = wire_auth(&lib_source)?;
    let mut enabled = vec![definition.facade_feature];
    if options.jwt {
        enabled.push("auth-jwt");
    }
    if options.oidc {
        enabled.push("auth-oidc-http");
    }
    if options.session {
        enabled.push("session");
    }
    if options.csrf {
        enabled.push("csrf");
    }
    let mut owned_features = Vec::new();
    for feature in &enabled {
        if enable_feature(&mut manifest, feature)? {
            owned_features.push((*feature).to_owned());
        }
    }
    feature_ownership::record(&mut manifest, "add-auth", &owned_features, Some(&enabled))?;
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    let inspection = ProjectInspection::inspect(manifest_path)?;
    if let CompositionContract::Manual { instruction } = &inspection.contract {
        return Err(format!("{}: {instruction}", inspection.scope_description()));
    }
    let application = inspection.application;
    let plan = CompositionPlan {
        module_id: definition.id.to_owned(),
        scope: CompositionScope::Application(application.clone()),
        package_manifest: Some(manifest_path.to_path_buf()),
        git_snapshot,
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
                    application: application.clone(),
                    resource_id: "src/lib.rs".to_owned(),
                },
                lib_path,
                lib_source,
                lib_output,
            ),
        ],
        creates: vec![PlannedFileCreate::new(
            ManagedResourceScope {
                application,
                resource_id: definition.security_resource.to_owned(),
            },
            security_path,
            AUTH_MODULE.to_owned(),
        )],
        deletes: Vec::new(),
        recovery: Some(RecoveryAction::Module(ModuleRecovery::AuthenticationAdd {
            owned_features,
        })),
    };
    plan.apply()?;

    Ok(format!(
        "Configured authentication and authorization ({}); protected routes now deny by default.",
        enabled.join(", ")
    ))
}

fn verify_existing_auth(
    manifest: &DocumentMut,
    lib_source: &str,
    security_path: &Path,
) -> Result<String, String> {
    let unwired = unwire_auth(lib_source)?;
    if wire_auth(&unwired)? != lib_source {
        return Err("authentication wiring has drifted; refusing an idempotent install".to_owned());
    }
    crate::file_ops::ensure_regular_file(security_path)?;
    let security_source = fs::read_to_string(security_path)
        .map_err(|error| format!("{}: {error}", security_path.display()))?;
    if security_source != AUTH_MODULE {
        return Err(format!(
            "{} has changed since authentication was installed; refusing an idempotent install",
            security_path.display()
        ));
    }
    if !dependency_has_feature(manifest, "axvora", authentication_module().facade_feature)? {
        return Err(
            "authentication wiring exists but its Cargo security feature is missing; inspect the project before retrying"
                .to_owned(),
        );
    }
    Ok("Authentication is already configured and verified; no files changed.".to_owned())
}

fn remove_auth(
    manifest_path: &Path,
    manifest_source: &str,
    manifest: &mut DocumentMut,
    lib_path: &Path,
    lib_source: &str,
    security_path: &Path,
    git_snapshot: Option<GitSnapshot>,
) -> Result<String, String> {
    let definition = authentication_module();
    if !lib_source.contains(definition.module_marker) {
        return Err("authentication is not configured; nothing to remove".to_owned());
    }
    if !lib_source.contains(definition.security_wiring_marker) {
        return Err(
            "src/lib.rs auth wiring was modified; refusing to remove authentication".to_owned(),
        );
    }
    let lib_output = unwire_auth(lib_source)?;
    crate::file_ops::ensure_regular_file(security_path)?;
    let security_source = fs::read_to_string(security_path)
        .map_err(|error| format!("{}: {error}", security_path.display()))?;
    require_removable(
        "authentication",
        &ResourceProvenance::ManagedBy {
            module_id: "authentication".to_owned(),
        },
        &ResourceSharing::Exclusive,
        if security_source == AUTH_MODULE {
            ResourceDrift::InSync
        } else {
            ResourceDrift::Modified
        },
    )
    .map_err(|error| format!("{}: {error}", security_path.display()))?;
    let owned_features =
        feature_ownership::read(manifest, "add-auth", &definition.managed_features)?;
    let required_features =
        feature_ownership::read_required(manifest, "add-auth", &definition.managed_features)?;
    let ownership_order = feature_ownership::operation_order(manifest)?;
    if owned_features.is_some() {
        let to_disable =
            feature_ownership::release(manifest, "add-auth", &definition.managed_features)?
                .unwrap_or_default();
        for feature in &to_disable {
            disable_feature(manifest, feature)?;
        }
    }
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    let inspection = ProjectInspection::inspect(manifest_path)?;
    if let CompositionContract::Manual { instruction } = &inspection.contract {
        return Err(format!("{}: {instruction}", inspection.scope_description()));
    }
    let application = inspection.application;
    let plan = CompositionPlan {
        module_id: "authentication.remove".to_owned(),
        scope: CompositionScope::Application(application.clone()),
        package_manifest: Some(manifest_path.to_path_buf()),
        git_snapshot,
        changes: vec![
            PlannedFileChange::new(
                ManagedResourceScope {
                    application: application.clone(),
                    resource_id: "Cargo.toml".to_owned(),
                },
                manifest_path.to_path_buf(),
                manifest_source.to_owned(),
                manifest_output,
            ),
            PlannedFileChange::new(
                ManagedResourceScope {
                    application: application.clone(),
                    resource_id: "src/lib.rs".to_owned(),
                },
                lib_path.to_path_buf(),
                lib_source.to_owned(),
                lib_output,
            ),
        ],
        creates: Vec::new(),
        deletes: vec![PlannedFileDelete::new(
            ManagedResourceScope {
                application,
                resource_id: definition.security_resource.to_owned(),
            },
            security_path.to_path_buf(),
            security_source,
        )],
        recovery: Some(RecoveryAction::Module(
            ModuleRecovery::AuthenticationRemove {
                owned_features,
                required_features,
                ownership_order,
            },
        )),
    };
    plan.apply()?;
    Ok("Removed authentication and authorization wiring and managed facade features.".to_owned())
}
