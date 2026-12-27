use super::*;

#[test]
fn refuses_to_apply_when_the_journal_key_cannot_be_read_or_created()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    let state = root.join(".axvora");
    fs::create_dir(&state)?;
    fs::create_dir(state.join("composition-journal.key"))?;
    fs::write(&manifest, "package-before")?;
    fs::write(&config, "config-before")?;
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
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: provider_instance_scope(manifest.clone()),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: Some(action),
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
        creates: Vec::new(),
        deletes: Vec::new(),
    };

    let error = match plan.apply() {
        Ok(()) => return Err("invalid journal key unexpectedly allowed apply".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("unsafe composition journal key path"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    assert_eq!(fs::read_to_string(config)?, "config-before");
    assert!(!state.join("composition-journal.json").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn journal_write_failure_leaves_every_application_resource_unchanged()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    let state = root.join(".axvora");
    fs::create_dir(&state)?;
    fs::write(state.join("composition.lock"), "")?;
    fs::write(state.join("composition-journal.key"), "00".repeat(32))?;
    fs::set_permissions(
        state.join("composition.lock"),
        fs::Permissions::from_mode(0o600),
    )?;
    fs::set_permissions(
        state.join("composition-journal.key"),
        fs::Permissions::from_mode(0o600),
    )?;
    fs::write(&manifest, "package-before")?;
    fs::write(&config, "config-before")?;
    fs::set_permissions(&state, fs::Permissions::from_mode(0o500))?;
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
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: provider_instance_scope(manifest.clone()),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        recovery: Some(action),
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
        creates: Vec::new(),
        deletes: Vec::new(),
    };

    let error = match plan.apply() {
        Ok(()) => return Err("read-only journal state unexpectedly allowed apply".into()),
        Err(error) => error,
    };
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700))?;

    assert!(error.contains("Permission denied"), "{error}");
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    assert_eq!(fs::read_to_string(config)?, "config-before");
    assert!(!state.join("composition-journal.json").exists());
    Ok(())
}
