use super::*;

#[test]
fn failed_partial_create_preserves_file_and_keeps_recovery_journal()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = directory.path().join("Cargo.toml");
    let created = directory.path().join("src/security.rs");
    fs::create_dir(directory.path().join("src"))?;
    fs::create_dir(directory.path().join(".axvora"))?;
    fs::write(&manifest, "package")?;
    fs::write(&created, "partial write")?;
    let action = RecoveryAction::DatabaseAdd(DatabaseAddRecovery {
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
    });
    let journal = crate::composition::recovery::begin(
        &root,
        &action,
        vec![(
            "src/security.rs".to_owned(),
            created.clone(),
            None,
            Some("complete write".to_owned()),
        )]
        .into_iter(),
    )?;
    let plan = CompositionPlan {
        module_id: "auth".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root,
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: Some(action),
        changes: Vec::new(),
        creates: vec![PlannedFileCreate::new(
            resource(&manifest, "src/security.rs"),
            created.clone(),
            "complete write".to_owned(),
        )],
        deletes: Vec::new(),
    };

    let error = plan.finish_failed_apply(
        0,
        1,
        0,
        "simulated write failure".to_owned(),
        Some(&journal),
    );

    assert!(error.contains("changed after creation"), "{error}");
    assert_eq!(fs::read_to_string(created)?, "partial write");
    assert!(journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn rollback_refuses_a_symlinked_resource_even_when_target_bytes_match()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    let target = directory.path().join("developer-copy.rs");
    let resource_path = root.join("src/security.rs");
    fs::create_dir(root.join("src"))?;
    fs::create_dir(root.join(".axvora"))?;
    fs::write(&manifest, "package")?;
    fs::write(&target, "expected")?;
    symlink(&target, &resource_path)?;
    let action = RecoveryAction::DatabaseAdd(DatabaseAddRecovery {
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
    });
    let journal = crate::composition::recovery::begin(
        &root,
        &action,
        vec![(
            "src/security.rs".to_owned(),
            resource_path.clone(),
            Some("expected".to_owned()),
            None,
        )]
        .into_iter(),
    )?;
    let plan = CompositionPlan {
        module_id: "auth.remove".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root: root.clone(),
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: Some(action),
        changes: Vec::new(),
        creates: Vec::new(),
        deletes: vec![PlannedFileDelete::new(
            resource(&manifest, "src/security.rs"),
            resource_path.clone(),
            "expected".to_owned(),
        )],
    };

    let error = plan.finish_failed_apply(
        0,
        0,
        1,
        "simulated later failure".to_owned(),
        Some(&journal),
    );

    assert!(
        error.contains("refusing unsafe composition resource"),
        "{error}"
    );
    assert!(
        fs::symlink_metadata(&resource_path)?
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(target)?, "expected");
    assert!(journal.exists());
    Ok(())
}
