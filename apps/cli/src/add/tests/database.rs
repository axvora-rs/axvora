use super::*;
use std::str::FromStr;

#[test]
fn adds_sqlite_database_attaches_service_and_enables_feature()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let message = add_database(&config, &manifest, "local", Some("sqlite"), None, None)?;
    assert!(message.contains("attached it to service `sales-api`"));

    let config: toml::Value = toml::from_str(&fs::read_to_string(&config)?)?;
    assert_eq!(
        config["databases"]["local"]["url"].as_str(),
        Some("sqlite://workbench.db?mode=rwc")
    );
    assert_eq!(
        config["services"]["sales-api"]["databases"][0].as_str(),
        Some("local")
    );
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(&manifest)?)?;
    let features = manifest["dependencies"]["axvora"]["features"]
        .as_array()
        .ok_or("features array")?;
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("api"))
    );
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("sqlite-migrations"))
    );
    Ok(())
}

#[test]
fn repeating_the_same_database_install_is_a_no_op() -> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    let source = directory.path().join("src/lib.rs");
    let before = [fs::read(&config)?, fs::read(&manifest)?, fs::read(&source)?];

    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;

    assert_eq!(fs::read(&config)?, before[0]);
    assert_eq!(fs::read(&manifest)?, before[1]);
    assert_eq!(fs::read(&source)?, before[2]);
    Ok(())
}

#[test]
fn database_plan_validates_without_mutating_project() -> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = directory.path().join("src/lib.rs");
    let before = [fs::read(&config)?, fs::read(&manifest)?, fs::read(&source)?];

    let plan = plan_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        Some("sales-api"),
    )?;

    assert!(plan.contains("Composition plan `database.sqlite`"));
    assert!(plan.contains("`axvora.toml`"));
    assert!(plan.contains("`Cargo.toml`"));
    assert!(plan.contains("`src/lib.rs`"));
    assert!(
        !plan.contains("local.db"),
        "plan output must omit connection URLs"
    );
    assert_eq!(fs::read(config)?, before[0]);
    assert_eq!(fs::read(manifest)?, before[1]);
    assert_eq!(fs::read(source)?, before[2]);
    Ok(())
}

#[test]
fn database_plan_records_cargo_feature_baseline_shape() -> Result<(), Box<dyn std::error::Error>> {
    for (dependency, expected_string, expected_features) in [
        ("axvora = \"0.2.2\"", true, false),
        ("axvora = { version = \"0.2.2\" }", false, false),
        (
            "axvora = { version = \"0.2.2\", features = [] }",
            false,
            true,
        ),
    ] {
        let manifest_source = MANIFEST.replace(
            "axvora = { path = \"/tmp/axvora\", features = [\"api\"] }",
            dependency,
        );
        let (_directory, manifest, config) = project(&manifest_source, CONFIG)?;
        let (plan, _) = super::super::database::prepare_database(
            &config,
            &manifest,
            "local",
            Some("sqlite"),
            Some("sqlite://local.db?mode=rwc"),
            None,
        )?;
        let Some(crate::composition::RecoveryAction::DatabaseAdd(action)) = plan.recovery else {
            return Err("database plan did not include database recovery metadata".into());
        };
        let Some(baseline) = action.cargo_feature_baseline else {
            return Err("database recovery did not record Cargo dependency shape".into());
        };
        assert_eq!(baseline.dependency_was_string, expected_string);
        assert_eq!(baseline.features_field_existed, expected_features);
    }
    Ok(())
}

#[test]
fn removing_one_database_preserves_other_provider_and_persistent_contents()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        Some("sales-api"),
    )?;
    add_database(
        &config,
        &manifest,
        "remote",
        Some("postgres"),
        Some("postgres://localhost/app"),
        Some("sales-api"),
    )?;
    let database_file = directory.path().join("local.db");
    fs::write(&database_file, "persistent database contents")?;
    let manifest_before = fs::read(&manifest)?;
    let source_before = fs::read(directory.path().join("src/lib.rs"))?;

    remove_database(&config, &manifest, "local")?;

    let configured: toml::Value = toml::from_str(&fs::read_to_string(&config)?)?;
    assert!(configured["databases"].get("local").is_none());
    assert_eq!(
        configured["databases"]["remote"]["url"].as_str(),
        Some("postgres://localhost/app")
    );
    assert_eq!(
        configured["services"]["sales-api"]["databases"][0].as_str(),
        Some("remote")
    );
    assert_eq!(fs::read(&manifest)?, manifest_before);
    assert_eq!(
        fs::read(directory.path().join("src/lib.rs"))?,
        source_before
    );
    assert_eq!(
        fs::read_to_string(database_file)?,
        "persistent database contents"
    );
    Ok(())
}

#[test]
fn removal_rejects_malformed_service_references_without_writing()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        Some("sales-api"),
    )?;
    let mut document = toml_edit::DocumentMut::from_str(&fs::read_to_string(&config)?)?;
    let databases = document["services"]["sales-api"]["databases"]
        .as_array_mut()
        .ok_or("service databases array")?;
    databases.push(7);
    fs::write(&config, document.to_string())?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("non-string references were accepted".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("must contain only string identifiers"),
        "unexpected validation error: {error}"
    );
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn database_removal_refuses_modified_instance_configuration()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    let mut document = toml_edit::DocumentMut::from_str(&fs::read_to_string(&config)?)?;
    document["databases"]["local"]["pool-size"] = toml_edit::value(12);
    fs::write(&config, document.to_string())?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("modified managed database configuration was removed".into()),
        Err(error) => error,
    };

    assert!(error.contains("modified"), "unexpected error: {error}");
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn database_removal_refuses_an_identical_preexisting_instance()
-> Result<(), Box<dyn std::error::Error>> {
    let config_with_existing =
        format!("{CONFIG}\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n");
    let (_directory, manifest, config) = project(MANIFEST, &config_with_existing)?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("pre-existing database configuration was removed".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("pre-existing external"),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn database_removal_refuses_to_delete_a_developer_comment_added_after_install()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    let installed = fs::read_to_string(&config)?;
    let updated = installed.replacen(
        "[databases.local]",
        "# developer note: keep this database for local diagnostics\n[databases.local]",
        1,
    );
    assert_ne!(installed, updated, "database table header was not found");
    fs::write(&config, &updated)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("removal unexpectedly deleted a developer comment".into()),
        Err(error) => error,
    };

    assert!(error.contains("modified"), "unexpected error: {error}");
    assert_eq!(fs::read_to_string(config)?, updated);
    Ok(())
}

#[test]
fn database_removal_refuses_to_delete_a_commented_service_database_reference()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        Some("sales-api"),
    )?;
    let mut document = toml_edit::DocumentMut::from_str(&fs::read_to_string(&config)?)?;
    let values = document["services"]["sales-api"]["databases"]
        .as_array_mut()
        .ok_or("service databases array")?;
    let local = values.get_mut(0).ok_or("local database reference")?;
    local
        .decor_mut()
        .set_suffix(" # developer note for local\n");
    fs::write(&config, document.to_string())?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("removal unexpectedly deleted a developer comment".into()),
        Err(error) => error,
    };

    assert!(error.contains("comment"), "unexpected error: {error}");
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn explicit_adoption_records_provenance_and_allows_safe_removal()
-> Result<(), Box<dyn std::error::Error>> {
    let config_with_existing =
        format!("{CONFIG}\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n");
    let (_directory, manifest, config) = project(MANIFEST, &config_with_existing)?;
    let config_before = fs::read(&config)?;
    assert!(
        add_database(
            &config,
            &manifest,
            "local",
            Some("sqlite"),
            Some("sqlite://local.db?mode=rwc"),
            None,
        )
        .is_err()
    );
    assert_eq!(fs::read(&config)?, config_before);

    add_database_with_adoption(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
        true,
    )?;
    let adopted = fs::read_to_string(&config)?;
    let marker = adopted
        .lines()
        .find(|line| line.contains("axvora-managed-resource:v1"))
        .ok_or("adoption marker missing")?;
    assert!(marker.contains("provenance=adopted"));
    assert!(marker.contains("sha256="));
    assert!(!marker.contains("sqlite://"));

    remove_database(&config, &manifest, "local")?;

    let remaining: toml::Value = toml::from_str(&fs::read_to_string(&config)?)?;
    assert!(remaining.get("databases").is_none());
    Ok(())
}

#[test]
fn database_removal_refuses_shared_service_references() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        Some("sales-api"),
    )?;
    let mut document = toml_edit::DocumentMut::from_str(&fs::read_to_string(&config)?)?;
    document["services"]["worker"] = toml_edit::table();
    document["services"]["worker"]["databases"] =
        toml_edit::value(toml_edit::Array::from_iter(["local"]));
    fs::write(&config, document.to_string())?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("shared provider instance was removed".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("still required by"),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn database_removal_preserves_a_preexisting_service_reference()
-> Result<(), Box<dyn std::error::Error>> {
    let config_with_reference =
        CONFIG.replace("enabled = true", "enabled = true\ndatabases = [\"local\"]");
    let config_with_database = format!(
        "{config_with_reference}\n[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n"
    );
    let (_directory, manifest, config) = project(MANIFEST, &config_with_database)?;
    add_database_with_adoption(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
        true,
    )?;
    let before = fs::read(&config)?;

    let error = match remove_database(&config, &manifest, "local") {
        Ok(_) => return Err("pre-existing service reference was removed".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("was not added by AXVORA"),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(config)?, before);
    Ok(())
}

#[test]
fn multiple_instances_of_one_provider_register_its_provider_once()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    for (name, url) in [
        ("primary", "postgres://localhost/primary"),
        ("analytics", "postgres://localhost/analytics"),
    ] {
        add_database(&config, &manifest, name, Some("postgres"), Some(url), None)?;
    }
    let source = fs::read_to_string(directory.path().join("src/lib.rs"))?;
    assert_eq!(
        source
            .matches("database::postgres::PostgresProvider")
            .count(),
        1
    );
    let config: toml::Value = toml::from_str(&fs::read_to_string(config)?)?;
    assert_eq!(
        config["databases"]
            .as_table()
            .ok_or("databases table")?
            .len(),
        2
    );
    Ok(())
}
