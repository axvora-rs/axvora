use super::super::scope::{ApplicationScope, CargoPackageScope};
use super::*;
use crate::composition::{DatabaseAddRecovery, RecoveryAction};

mod crash;
mod git;
mod journal;
mod safety;

fn provider_instance_scope(manifest: PathBuf) -> CompositionScope {
    CompositionScope::ProviderInstance(super::super::scope::ProviderInstanceScope {
        provider: super::super::scope::ProviderScope {
            application: super::super::scope::ApplicationScope {
                root: manifest
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .to_path_buf(),
                package: super::super::scope::CargoPackageScope {
                    manifest,
                    name: "app".to_owned(),
                },
            },
            provider_id: "sqlite".to_owned(),
        },
        instance_id: "primary".to_owned(),
    })
}

fn resource(manifest: &std::path::Path, resource_id: &str) -> ManagedResourceScope {
    let application = super::super::scope::ApplicationScope {
        root: manifest
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf(),
        package: super::super::scope::CargoPackageScope {
            manifest: manifest.to_path_buf(),
            name: "app".to_owned(),
        },
    };
    ManagedResourceScope {
        application,
        resource_id: resource_id.to_owned(),
    }
}

#[test]
fn refuses_stale_inputs_before_writing_any_file() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let first = directory.path().join("first.toml");
    let second = directory.path().join("second.toml");
    fs::write(&manifest, "package-before")?;
    fs::write(&first, "first-before")?;
    fs::write(&second, "second-before")?;
    let plan = CompositionPlan {
        module_id: "example".to_owned(),
        scope: provider_instance_scope(manifest.clone()),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        creates: Vec::new(),
        deletes: Vec::new(),
        recovery: None,
        changes: vec![
            PlannedFileChange::new(
                resource(&manifest, "Cargo.toml"),
                manifest.clone(),
                "package-before".to_owned(),
                "package-after".to_owned(),
            ),
            PlannedFileChange::new(
                resource(&manifest, "first.toml"),
                first.clone(),
                "first-before".to_owned(),
                "first-after".to_owned(),
            ),
            PlannedFileChange::new(
                resource(&manifest, "second.toml"),
                second.clone(),
                "second-before".to_owned(),
                "second-after".to_owned(),
            ),
        ],
    };
    fs::write(&second, "developer-edit")?;

    assert!(plan.apply().is_err());
    assert_eq!(fs::read_to_string(first)?, "first-before");
    assert_eq!(fs::read_to_string(second)?, "developer-edit");
    Ok(())
}

#[test]
fn apply_verifies_every_planned_file() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let config = directory.path().join("axvora.toml");
    fs::write(&manifest, "package-before")?;
    fs::write(&config, "config-before")?;
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: provider_instance_scope(manifest.clone()),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        creates: Vec::new(),
        deletes: Vec::new(),
        recovery: None,
        changes: vec![
            PlannedFileChange::new(
                resource(&manifest, "Cargo.toml"),
                manifest.clone(),
                "package-before".to_owned(),
                "package-after".to_owned(),
            ),
            PlannedFileChange::new(
                resource(&manifest, "axvora.toml"),
                config.clone(),
                "config-before".to_owned(),
                "config-after".to_owned(),
            ),
        ],
    };

    plan.apply()?;
    plan.verify()?;
    assert_eq!(fs::read_to_string(config)?, "config-after");
    Ok(())
}

#[test]
fn creates_new_managed_resources_and_refuses_existing_paths()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let library = directory.path().join("src/lib.rs");
    let security = directory.path().join("src/security.rs");
    fs::create_dir(directory.path().join("src"))?;
    fs::write(&manifest, "package-before")?;
    fs::write(&library, "library-before")?;
    let plan = CompositionPlan {
        module_id: "auth".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root: directory.path().to_path_buf(),
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: None,
        changes: vec![
            PlannedFileChange::new(
                resource(&manifest, "Cargo.toml"),
                manifest.clone(),
                "package-before".to_owned(),
                "package-after".to_owned(),
            ),
            PlannedFileChange::new(
                resource(&manifest, "src/lib.rs"),
                library.clone(),
                "library-before".to_owned(),
                "library-after".to_owned(),
            ),
        ],
        creates: vec![PlannedFileCreate::new(
            resource(&manifest, "src/security.rs"),
            security.clone(),
            "security-source".to_owned(),
        )],
        deletes: Vec::new(),
    };

    plan.apply()?;
    assert_eq!(fs::read_to_string(&manifest)?, "package-after");
    assert_eq!(fs::read_to_string(&library)?, "library-after");
    assert_eq!(fs::read_to_string(&security)?, "security-source");

    let before = fs::read_to_string(&manifest)?;
    assert!(plan.apply().is_err());
    assert_eq!(fs::read_to_string(manifest)?, before);
    Ok(())
}

#[test]
fn restores_existing_changes_when_new_resource_creation_fails()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let library = directory.path().join("src/lib.rs");
    let missing_parent = directory.path().join("missing/security.rs");
    fs::write(&manifest, "package-before")?;
    fs::create_dir(directory.path().join("src"))?;
    fs::write(&library, "library-before")?;
    let plan = CompositionPlan {
        module_id: "auth".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root: directory.path().to_path_buf(),
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: None,
        changes: vec![PlannedFileChange::new(
            resource(&manifest, "Cargo.toml"),
            manifest.clone(),
            "package-before".to_owned(),
            "package-after".to_owned(),
        )],
        creates: vec![PlannedFileCreate::new(
            resource(&manifest, "src/security.rs"),
            missing_parent,
            "security-source".to_owned(),
        )],
        deletes: Vec::new(),
    };

    assert!(plan.apply().is_err());
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    Ok(())
}

#[cfg(unix)]
#[test]
fn permission_failure_during_a_multi_file_apply_restores_earlier_writes()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let restricted_directory = directory.path().join("restricted");
    let root = directory.path().canonicalize()?;
    let config = restricted_directory.join("axvora.toml");
    fs::create_dir(&restricted_directory)?;
    fs::write(&manifest, "package-before")?;
    fs::write(&config, "config-before")?;
    fs::set_permissions(&restricted_directory, fs::Permissions::from_mode(0o500))?;
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root,
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: Some(RecoveryAction::DatabaseAdd(DatabaseAddRecovery {
            database_name: "local".to_owned(),
            provider: "sqlite".to_owned(),
            facade_dependency: "axvora".to_owned(),
            service: None,
            database_added: false,
            ownership_marker_added: false,
            database_table_added: false,
            service_reference_added: false,
            service_database_list_added: false,
            feature_added: false,
            cargo_feature_baseline: None,
            provider_registration_added: false,
            database_import_added: false,
        })),
        creates: Vec::new(),
        deletes: Vec::new(),
        changes: vec![
            PlannedFileChange::new(
                resource(&manifest, "Cargo.toml"),
                manifest.clone(),
                "package-before".to_owned(),
                "package-after".to_owned(),
            ),
            PlannedFileChange::new(
                resource(&manifest, "axvora.toml"),
                config.clone(),
                "config-before".to_owned(),
                "config-after".to_owned(),
            ),
        ],
    };

    let error = match plan.apply() {
        Ok(()) => return Err("restricted directory unexpectedly allowed replacement".into()),
        Err(error) => error,
    };
    fs::set_permissions(&restricted_directory, fs::Permissions::from_mode(0o700))?;

    assert!(error.contains("Permission denied"), "{error}");
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    assert_eq!(fs::read_to_string(config)?, "config-before");
    assert!(
        !directory
            .path()
            .join(".axvora/composition-journal.json")
            .exists()
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn restores_existing_changes_when_managed_resource_deletion_fails()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let manifest = directory.path().join("Cargo.toml");
    let source_directory = directory.path().join("src");
    let security = source_directory.join("security.rs");
    fs::create_dir(&source_directory)?;
    fs::write(&manifest, "package-before")?;
    fs::write(&security, "security-source")?;
    fs::set_permissions(&source_directory, fs::Permissions::from_mode(0o555))?;
    let plan = CompositionPlan {
        module_id: "auth.remove".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root: directory.path().to_path_buf(),
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: None,
        changes: vec![PlannedFileChange::new(
            resource(&manifest, "Cargo.toml"),
            manifest.clone(),
            "package-before".to_owned(),
            "package-after".to_owned(),
        )],
        creates: Vec::new(),
        deletes: vec![PlannedFileDelete::new(
            resource(&manifest, "src/security.rs"),
            security.clone(),
            "security-source".to_owned(),
        )],
    };

    assert!(plan.apply().is_err());
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    assert_eq!(fs::read_to_string(&security)?, "security-source");
    fs::set_permissions(source_directory, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
