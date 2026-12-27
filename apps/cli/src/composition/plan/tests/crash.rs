use super::{provider_instance_scope, resource};
use crate::composition::{
    CompositionPlan, DatabaseAddRecovery, PlannedFileChange, RecoveryAction, recover,
};
use std::{fs, path::PathBuf, process::Command, str::FromStr};

const MANIFEST_BEFORE: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
const CONFIG_BEFORE: &str = "[application]\nname = \"app\"\nenvironment = \"development\"\n\n[services.app]\nenabled = true\n";
const CONFIG_AFTER: &str = "[application]\nname = \"app\"\nenvironment = \"development\"\n\n[services.app]\nenabled = true\n\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n";

#[test]
fn recovery_resumes_after_the_installer_process_exits_mid_transaction()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    fs::write(&manifest, MANIFEST_BEFORE)?;
    fs::write(&config, CONFIG_BEFORE)?;

    let status = Command::new(std::env::current_exe()?)
        .current_dir(&root)
        .env_clear()
        .env("AXVORA_TEST_EXIT_AFTER_COMPOSITION_WRITE", "1")
        .env("AXVORA_CRASH_TEST_ROOT", &root)
        .args([
            "--exact",
            "composition::plan::tests::crash::composition_process_exit_child",
        ])
        .status()?;
    assert_eq!(status.code(), Some(86), "child must exit at the failpoint");
    assert_ne!(fs::read_to_string(&manifest)?, MANIFEST_BEFORE);
    assert_eq!(fs::read_to_string(&config)?, CONFIG_BEFORE);
    assert!(root.join(".axvora/composition-journal.json").is_file());

    let recovery = recover(&root)?;

    assert!(recovery.contains("safely rolled back"), "{recovery}");
    assert_eq!(fs::read_to_string(&manifest)?, MANIFEST_BEFORE);
    assert_eq!(fs::read_to_string(&config)?, CONFIG_BEFORE);
    assert!(!root.join(".axvora/composition-journal.json").exists());
    Ok(())
}

#[test]
fn composition_process_exit_child() -> Result<(), Box<dyn std::error::Error>> {
    let Some(root) = std::env::var_os("AXVORA_CRASH_TEST_ROOT") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    let mut cargo = toml_edit::DocumentMut::from_str(MANIFEST_BEFORE)?;
    crate::add::enable_dependency_feature(&mut cargo, "axvora", "sqlite-migrations")?;
    let manifest_after = cargo.to_string();
    let recovery = DatabaseAddRecovery {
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
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: provider_instance_scope(manifest.clone()),
        package_manifest: Some(manifest.clone()),
        git_snapshot: None,
        changes: vec![
            PlannedFileChange::new(
                resource(&manifest, "Cargo.toml"),
                manifest,
                MANIFEST_BEFORE.to_owned(),
                manifest_after,
            ),
            PlannedFileChange::new(
                resource(&root.join("Cargo.toml"), "axvora.toml"),
                config,
                CONFIG_BEFORE.to_owned(),
                CONFIG_AFTER.to_owned(),
            ),
        ],
        creates: Vec::new(),
        deletes: Vec::new(),
        recovery: Some(RecoveryAction::DatabaseAdd(recovery)),
    };
    plan.apply()?;
    Err("process exit failpoint was not reached".into())
}
