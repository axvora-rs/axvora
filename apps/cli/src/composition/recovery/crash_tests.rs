use super::super::*;
use std::{fs, path::PathBuf, process::Command, str::FromStr};
use toml_edit::DocumentMut;

const MANIFEST_BEFORE: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
const CONFIG_BEFORE: &str = "[application]\nname = \"app\"\nenvironment = \"development\"\n";
const CHILD_ROOT: &str = "AXVORA_RECOVERY_RESUME_TEST_ROOT";

#[test]
fn recovery_resumes_after_process_termination_between_resource_restores()
-> Result<(), Box<dyn std::error::Error>> {
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        recover(&root)?;
        return Err("recovery failpoint was not reached".into());
    }

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    let config = root.join("axvora.toml");
    fs::create_dir(root.join(".axvora"))?;
    fs::write(&manifest, MANIFEST_BEFORE)?;
    fs::write(&config, CONFIG_BEFORE)?;

    let mut cargo = DocumentMut::from_str(MANIFEST_BEFORE)?;
    crate::add::enable_dependency_feature(&mut cargo, "axvora", "sqlite-migrations")?;
    let manifest_after = cargo.to_string();
    let config_after = format!("{CONFIG_BEFORE}\n[databases.local]\nurl = \"sqlite://local.db\"\n");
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
        &RecoveryAction::DatabaseAdd(action),
        [
            (
                "axvora.toml".to_owned(),
                config.clone(),
                Some(CONFIG_BEFORE.to_owned()),
                Some(config_after.clone()),
            ),
            (
                "Cargo.toml".to_owned(),
                manifest.clone(),
                Some(MANIFEST_BEFORE.to_owned()),
                Some(manifest_after.clone()),
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&config, config_after)?;
    fs::write(&manifest, manifest_after)?;

    let status = Command::new(std::env::current_exe()?)
        .env_clear()
        .env(CHILD_ROOT, &root)
        .env("AXVORA_TEST_EXIT_AFTER_RECOVERY_WRITE", "1")
        .args([
            "--exact",
            "composition::recovery::tests::crash_tests::recovery_resumes_after_process_termination_between_resource_restores",
        ])
        .status()?;
    assert_eq!(
        status.code(),
        Some(87),
        "child must stop after the first restore"
    );
    assert_eq!(fs::read_to_string(&config)?, CONFIG_BEFORE);
    assert!(fs::read_to_string(&manifest)?.contains("sqlite-migrations"));
    assert!(journal.is_file());

    assert!(recover(&root)?.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(&config)?, CONFIG_BEFORE);
    assert_eq!(fs::read_to_string(&manifest)?, MANIFEST_BEFORE);
    assert!(!journal.exists());
    Ok(())
}
