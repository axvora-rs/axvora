use super::super::*;
use std::{fs, str::FromStr};
use toml_edit::{DocumentMut, Item};

#[test]
fn recovery_removes_only_the_marker_from_an_interrupted_explicit_adoption()
-> Result<(), Box<dyn std::error::Error>> {
    let before =
        "# developer-owned note\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n";
    let mut after = DocumentMut::from_str(before)?;
    let database = after
        .get_mut("databases")
        .and_then(Item::as_table_mut)
        .and_then(|databases| databases.get_mut("local"))
        .and_then(Item::as_table_mut)
        .ok_or("test database table")?;
    super::super::super::mark_adopted(database, "database.sqlite");
    let after = after.to_string();
    let action = DatabaseAddRecovery {
        database_name: "local".to_owned(),
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        service: None,
        database_added: false,
        ownership_marker_added: true,
        database_table_added: false,
        service_reference_added: false,
        service_database_list_added: false,
        feature_added: false,
        cargo_feature_baseline: None,
        provider_registration_added: false,
        database_import_added: false,
    };

    let restored = undo::resource(
        "axvora.toml",
        Some(after),
        &RecoveryAction::DatabaseAdd(action),
    )?;

    assert_eq!(restored, Some(before.to_owned()));
    Ok(())
}

#[test]
fn recovery_releases_only_the_service_reference_added_by_database_composition()
-> Result<(), Box<dyn std::error::Error>> {
    let before = "[application]\nname = \"app\"\n\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n\n[services.worker]\nenabled = true\n";
    let mut before_document = DocumentMut::from_str(before)?;
    let database = before_document
        .get_mut("databases")
        .and_then(Item::as_table_mut)
        .and_then(|databases| databases.get_mut("local"))
        .and_then(Item::as_table_mut)
        .ok_or("test database table")?;
    super::super::super::mark_managed(database, "database.sqlite");
    let before_document = before_document.to_string();
    let mut after_document = DocumentMut::from_str(&before_document)?;
    after_document["services"]["worker"]["databases"] =
        toml_edit::value(toml_edit::Array::from_iter(["local"]));
    let database = after_document
        .get_mut("databases")
        .and_then(Item::as_table_mut)
        .and_then(|databases| databases.get_mut("local"))
        .and_then(Item::as_table_mut)
        .ok_or("test database table")?;
    super::super::super::record_owned_service_reference(database, "worker")?;
    let after_document = after_document.to_string();
    let action = DatabaseAddRecovery {
        database_name: "local".to_owned(),
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        service: Some("worker".to_owned()),
        database_added: false,
        ownership_marker_added: false,
        database_table_added: false,
        service_reference_added: true,
        service_database_list_added: true,
        feature_added: false,
        cargo_feature_baseline: None,
        provider_registration_added: false,
        database_import_added: false,
    };

    let restored = undo::resource(
        "axvora.toml",
        Some(after_document),
        &RecoveryAction::DatabaseAdd(action),
    )?;

    assert_eq!(restored, Some(before_document));
    Ok(())
}

#[test]
fn recovery_rolls_back_partial_database_install_without_journaling_urls()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let config_path = root.join("axvora.toml");
    let manifest_path = root.join("Cargo.toml");
    let source_path = root.join("src/lib.rs");
    fs::create_dir(root.join("src"))?;
    fs::create_dir(root.join(".axvora"))?;
    let config_before = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n\n[services.sales-api]\nenabled = true\n";
    let manifest_before = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let source_before = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\nfn compose(config: ApplicationConfig) {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n}\n";
    fs::write(&config_path, config_before)?;
    fs::write(&manifest_path, manifest_before)?;
    fs::write(&source_path, source_before)?;

    let mut config = DocumentMut::from_str(config_before)?;
    config["databases"] = toml_edit::Item::Table(toml_edit::Table::new());
    let mut database = toml_edit::Table::new();
    database.insert("url", toml_edit::value("sqlite://private.db?mode=rwc"));
    config["databases"]
        .as_table_mut()
        .ok_or("test database table")?
        .insert("local", toml_edit::Item::Table(database));
    config["services"]["sales-api"]["databases"] = toml_edit::value(toml_edit::Array::new());
    config["services"]["sales-api"]["databases"]
        .as_array_mut()
        .ok_or("test service database list")?
        .push("local");
    let config_after = config.to_string();
    let mut manifest = DocumentMut::from_str(manifest_before)?;
    crate::add::enable_dependency_feature(&mut manifest, "axvora", "sqlite-migrations")?;
    let manifest_after = manifest.to_string();
    let source_after = crate::add::wire_database_provider(source_before, "sqlite")?;
    let action = DatabaseAddRecovery {
        database_name: "local".to_owned(),
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        service: Some("sales-api".to_owned()),
        database_added: true,
        ownership_marker_added: false,
        database_table_added: true,
        service_reference_added: true,
        service_database_list_added: true,
        feature_added: true,
        cargo_feature_baseline: None,
        provider_registration_added: true,
        database_import_added: true,
    };
    assert_eq!(
        undo::resource(
            "axvora.toml",
            Some(config_after.clone()),
            &RecoveryAction::DatabaseAdd(action.clone()),
        )?,
        Some(config_before.to_owned())
    );
    let journal = begin(
        &root,
        &RecoveryAction::DatabaseAdd(action.clone()),
        [
            (
                "axvora.toml".to_owned(),
                config_path.clone(),
                config_before.to_owned(),
                config_after.clone(),
            ),
            (
                "Cargo.toml".to_owned(),
                manifest_path.clone(),
                manifest_before.to_owned(),
                manifest_after,
            ),
            (
                "src/lib.rs".to_owned(),
                source_path.clone(),
                source_before.to_owned(),
                source_after,
            ),
        ]
        .into_iter(),
    )?;
    let journal_text = fs::read_to_string(&journal)?;
    assert!(!journal_text.contains("private.db"));
    fs::write(&config_path, config_after)?;

    let outcome = recover(&root)?;

    assert!(outcome.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(config_path)?, config_before);
    assert_eq!(fs::read_to_string(manifest_path)?, manifest_before);
    assert_eq!(fs::read_to_string(source_path)?, source_before);
    assert!(!journal.exists());
    Ok(())
}
