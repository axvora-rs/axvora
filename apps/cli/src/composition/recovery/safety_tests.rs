use super::super::*;
use std::{fs, str::FromStr};
use toml_edit::DocumentMut;

#[test]
fn recovery_without_journal_does_not_create_project_state() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;

    let outcome = recover(directory.path())?;

    assert!(outcome.contains("No interrupted"));
    assert!(!directory.path().join(".axvora").exists());
    Ok(())
}

#[test]
fn recovery_refuses_drift_and_preserves_journal_for_a_later_retry()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db?mode=rwc\"\n");
    fs::write(&config_path, &after)?;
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
        feature_added: false,
        cargo_feature_baseline: None,
        provider_registration_added: false,
        database_import_added: false,
    };
    let journal = begin(
        &root,
        &RecoveryAction::DatabaseAdd(action.clone()),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after,
        )]
        .into_iter(),
    )?;
    let edited = "[application]\nname = \"developer-edit\"\nenvironment = \"development\"\n";
    fs::write(&config_path, edited)?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted drift".into()),
        Err(error) => error,
    };

    assert!(error.contains("modified resources"));
    assert_eq!(fs::read_to_string(&config_path)?, edited);
    assert!(journal.exists());
    Ok(())
}

#[test]
fn recovery_rejects_journal_metadata_tampering_without_writing_resources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    fs::write(&config_path, &after)?;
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
        feature_added: false,
        cargo_feature_baseline: None,
        provider_registration_added: false,
        database_import_added: false,
    };
    let journal = begin(
        &root,
        &RecoveryAction::DatabaseAdd(action.clone()),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after.clone(),
        )]
        .into_iter(),
    )?;
    let source = fs::read_to_string(&journal)?;
    let tampered = source.replace("\"local\"", "\"other\"");
    fs::write(&journal, tampered)?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted journal tampering".into()),
        Err(error) => error,
    };

    assert!(error.contains("integrity check failed"));
    assert_eq!(fs::read_to_string(config_path)?, after);
    assert!(journal.exists());
    Ok(())
}

#[test]
fn recovery_refuses_corrupted_journal_json_without_writing_resources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    fs::write(&config_path, &after)?;
    let journal = begin(
        &root,
        &database_recovery_action(),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after.clone(),
        )]
        .into_iter(),
    )?;
    fs::write(&journal, "{invalid journal json")?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted corrupted journal JSON".into()),
        Err(error) => error,
    };

    assert!(error.contains("composition journal is invalid"));
    assert_eq!(fs::read_to_string(config_path)?, after);
    assert!(journal.exists());
    Ok(())
}

#[test]
fn recovery_refuses_a_missing_key_without_modifying_resources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    fs::write(&config_path, &after)?;
    let journal = begin(
        &root,
        &database_recovery_action(),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after.clone(),
        )]
        .into_iter(),
    )?;
    fs::remove_file(key_path(&journal))?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly proceeded without its journal key".into()),
        Err(error) => error,
    };

    assert!(error.contains("missing journal key"));
    assert_eq!(fs::read_to_string(config_path)?, after);
    assert!(journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn recovery_refuses_a_symlinked_resource_without_touching_its_target()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    let outside = directory.path().join("outside.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    let external = "developer-owned external file";
    fs::write(&config_path, &after)?;
    fs::write(&outside, external)?;
    let journal = begin(
        &root,
        &database_recovery_action(),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after,
        )]
        .into_iter(),
    )?;
    fs::remove_file(&config_path)?;
    symlink(&outside, &config_path)?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted a symlinked resource".into()),
        Err(error) => error,
    };

    assert!(error.contains("unsafe composition resource"));
    assert_eq!(fs::read_to_string(outside)?, external);
    assert!(journal.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn recovery_refuses_a_hard_linked_resource_without_changing_either_name()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    let external_name = root.join("developer-copy.toml");
    fs::create_dir(root.join(".axvora"))?;
    let before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let after = format!("{before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    fs::write(&config_path, &after)?;
    let journal = begin(
        &root,
        &database_recovery_action(),
        [(
            "axvora.toml".to_owned(),
            config_path.clone(),
            before.to_owned(),
            after.clone(),
        )]
        .into_iter(),
    )?;
    fs::hard_link(&config_path, &external_name)?;

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted a hard-linked resource".into()),
        Err(error) => error,
    };

    assert!(error.contains("hard-linked composition resource"));
    assert_eq!(fs::read_to_string(&config_path)?, after);
    assert_eq!(fs::read_to_string(&external_name)?, after);
    assert!(journal.exists());
    Ok(())
}

fn database_recovery_action() -> RecoveryAction {
    RecoveryAction::DatabaseAdd(DatabaseAddRecovery {
        database_name: "local".to_owned(),
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        service: None,
        database_added: true,
        ownership_marker_added: false,
        database_table_added: true,
        service_reference_added: false,
        service_database_list_added: false,
        feature_added: false,
        cargo_feature_baseline: None,
        provider_registration_added: false,
        database_import_added: false,
    })
}

#[test]
fn recovery_resumes_after_a_partial_rollback() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    let manifest_path = root.join("Cargo.toml");
    fs::create_dir(root.join(".axvora"))?;
    let config_before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n";
    let config_after = format!("{config_before}\n[databases.local]\nurl = \"sqlite://test.db\"\n");
    let manifest_before = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let mut manifest = DocumentMut::from_str(manifest_before)?;
    crate::add::enable_dependency_feature(&mut manifest, "axvora", "sqlite-migrations")?;
    let manifest_after = manifest.to_string();
    fs::write(&config_path, &config_after)?;
    fs::write(&manifest_path, &manifest_after)?;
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
        provider_registration_added: false,
        database_import_added: false,
    };
    let journal = begin(
        &root,
        &RecoveryAction::DatabaseAdd(action.clone()),
        [
            (
                "axvora.toml".to_owned(),
                config_path.clone(),
                config_before.to_owned(),
                config_after,
            ),
            (
                "Cargo.toml".to_owned(),
                manifest_path.clone(),
                manifest_before.to_owned(),
                manifest_after,
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&config_path, config_before)?;

    let outcome = recover(&root)?;

    assert!(outcome.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(config_path)?, config_before);
    assert_eq!(fs::read_to_string(manifest_path)?, manifest_before);
    assert!(!journal.exists());
    Ok(())
}
