use super::super::*;
#[cfg(unix)]
use std::str::FromStr;

fn authentication_action() -> RecoveryAction {
    RecoveryAction::Module(ModuleRecovery::AuthenticationAdd {
        owned_features: Vec::new(),
    })
}

#[cfg(unix)]
fn pending_journal(root: &Path, resource: &Path, after: &str) -> Result<PathBuf, String> {
    begin(
        root,
        &authentication_action(),
        [(
            "src/security.rs".to_owned(),
            resource.to_path_buf(),
            None,
            Some(after.to_owned()),
        )]
        .into_iter(),
    )
}

#[test]
fn legacy_database_journal_action_keeps_its_v1_serialization()
-> Result<(), Box<dyn std::error::Error>> {
    let action = DatabaseAddRecovery {
        database_name: "local".to_owned(),
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        service: None,
        database_added: true,
        ownership_marker_added: false,
        database_table_added: true,
        service_reference_added: false,
        service_database_list_added: false,
        feature_added: true,
        cargo_feature_baseline: None,
        provider_registration_added: true,
        database_import_added: true,
    };
    assert_eq!(
        serde_json::to_string(&action)?,
        r#"{"database_name":"local","provider":"sqlite","facade_dependency":"axvora","service":null,"database_added":true,"database_table_added":true,"service_reference_added":false,"service_database_list_added":false,"feature_added":true,"provider_registration_added":true,"database_import_added":true}"#
    );
    Ok(())
}

#[test]
fn legacy_v1_journal_without_git_state_remains_recoverable()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    fs::create_dir(root.join(".axvora"))?;
    fs::create_dir(root.join("src"))?;
    let resource = root.join("src/security.rs");
    let journal = begin(
        &root,
        &authentication_action(),
        [(
            "src/security.rs".to_owned(),
            resource.clone(),
            None,
            Some("generated".to_owned()),
        )]
        .into_iter(),
    )?;
    fs::write(&resource, "generated")?;

    let key = load_existing_key(&root)?;
    let mut legacy = read_journal(&journal, &key)?;
    legacy.version = 1;
    legacy.git_state = None;
    write_journal(&journal, &legacy, &key)?;

    let message = recover(&root)?;
    assert!(message.contains("safely rolled back"));
    assert!(!resource.exists());
    assert!(!journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn failed_commit_keeps_applying_journal_for_recovery() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let state = root.join(".axvora");
    let source_dir = root.join("src");
    let resource = source_dir.join("security.rs");
    let after = "generated security module";
    fs::create_dir(&state)?;
    fs::create_dir(&source_dir)?;
    fs::write(&resource, after)?;
    let journal = pending_journal(&root, &resource, after)?;
    let key = state.join("composition-journal.key");
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644))?;

    let error = match mark_committed(&journal) {
        Ok(()) => return Err("insecure journal key unexpectedly allowed commit".into()),
        Err(error) => error,
    };
    assert!(error.contains("owner-only"), "{error}");
    assert!(fs::read_to_string(&journal)?.contains("Applying"));
    assert_eq!(fs::read_to_string(&resource)?, after);

    fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
    assert!(recover(&root)?.contains("rolled back"));
    assert!(!resource.exists());
    assert!(!journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn failed_journal_cleanup_keeps_committed_resources_and_is_retryable()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let state = root.join(".axvora");
    let source_dir = root.join("src");
    let resource = source_dir.join("security.rs");
    let after = "generated security module";
    fs::create_dir(&state)?;
    fs::create_dir(&source_dir)?;
    fs::write(&resource, after)?;
    let journal = pending_journal(&root, &resource, after)?;
    mark_committed(&journal)?;
    fs::set_permissions(&state, fs::Permissions::from_mode(0o500))?;

    let error = match clear(&journal) {
        Ok(()) => return Err("read-only journal directory unexpectedly allowed cleanup".into()),
        Err(error) => error,
    };
    assert!(error.contains("Permission denied"), "{error}");
    assert!(journal.is_file());
    assert_eq!(fs::read_to_string(&resource)?, after);

    fs::set_permissions(&state, fs::Permissions::from_mode(0o700))?;
    assert!(recover(&root)?.contains("committed"));
    assert_eq!(fs::read_to_string(resource)?, after);
    assert!(!journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn process_termination_after_partial_apply_is_recoverable() -> Result<(), Box<dyn std::error::Error>>
{
    const CHILD_ROOT: &str = "AXVORA_RECOVERY_CRASH_TEST_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let first = root.join("Cargo.toml");
        let second = root.join("src/config.rs");
        let _lock = ProjectLock::acquire(&root)
            .map_err(|error| format!("child could not acquire project lock: {error}"))?;
        let manifest_before = fs::read_to_string(&first)?;
        let mut manifest = toml_edit::DocumentMut::from_str(&manifest_before)?;
        let dependency_before = manifest
            .get("dependencies")
            .and_then(toml_edit::Item::as_table)
            .and_then(|dependencies| dependencies.get("axvora"))
            .ok_or("test manifest has no axvora dependency")?;
        let cargo_feature_baseline = CargoFeatureBaseline {
            dependency_was_string: matches!(
                dependency_before,
                toml_edit::Item::Value(value) if value.is_str()
            ),
            features_field_existed: dependency_before
                .as_inline_table()
                .is_some_and(|dependency| dependency.contains_key("features"))
                || dependency_before
                    .as_table()
                    .is_some_and(|dependency| dependency.contains_key("features")),
        };
        crate::add::enable_dependency_feature(&mut manifest, "axvora", "sqlite-migrations")?;
        let manifest_after = manifest.to_string();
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
            feature_added: true,
            cargo_feature_baseline: Some(cargo_feature_baseline),
            provider_registration_added: false,
            database_import_added: false,
        });
        let config_before = fs::read_to_string(&second)?;
        let journal = begin(
            &root,
            &action,
            [
                (
                    "Cargo.toml".to_owned(),
                    first.clone(),
                    Some(manifest_before.clone()),
                    Some(manifest_after.clone()),
                ),
                (
                    "src/config.rs".to_owned(),
                    second.clone(),
                    Some(config_before.clone()),
                    Some(config_before),
                ),
            ]
            .into_iter(),
        )
        .map_err(|error| format!("child could not persist recovery journal: {error}"))?;
        crate::file_ops::atomic_write_if_unchanged(&first, &manifest_before, &manifest_after)?;
        assert!(journal.is_file());
        std::process::exit(73);
    }

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let source_dir = root.join("src");
    let first = root.join("Cargo.toml");
    let second = source_dir.join("config.rs");
    fs::create_dir(&source_dir)?;
    fs::write(
        &first,
        "[package]\nname = \"crash-recovery\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = \"0.2.2\"\n",
    )?;
    fs::write(&second, "before config")?;

    let status = std::process::Command::new(std::env::current_exe()?)
        .env_clear()
        .env(CHILD_ROOT, &root)
        .args([
            "--exact",
            "composition::recovery::tests::lifecycle_tests::process_termination_after_partial_apply_is_recoverable",
        ])
        .status()?;
    assert_eq!(
        status.code(),
        Some(73),
        "child process did not stop at the simulated crash boundary: {status}"
    );
    assert!(fs::read_to_string(&first)?.contains("sqlite-migrations"));
    assert_eq!(fs::read_to_string(&second)?, "before config");
    assert!(root.join(".axvora/composition-journal.json").is_file());

    assert!(recover(&root)?.contains("safely rolled back"));
    assert!(!fs::read_to_string(first)?.contains("sqlite-migrations"));
    assert_eq!(fs::read_to_string(second)?, "before config");
    assert!(!root.join(".axvora/composition-journal.json").exists());
    Ok(())
}
