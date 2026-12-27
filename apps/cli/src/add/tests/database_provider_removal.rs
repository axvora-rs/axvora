use super::*;

#[test]
fn provider_removal_uninstalls_only_the_selected_provider() -> Result<(), Box<dyn std::error::Error>>
{
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = manifest
        .parent()
        .ok_or("project has no parent")?
        .join("src/lib.rs");
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    add_database(
        &config,
        &manifest,
        "remote",
        Some("postgres"),
        Some("postgres://db.example/app"),
        None,
    )?;
    remove_database(&config, &manifest, "remote")?;
    let source_before = fs::read_to_string(&source)?;
    assert!(source_before.contains("database::postgres::PostgresProvider"));
    assert!(source_before.contains("database::sqlite::SqliteProvider"));

    remove_database_provider(&config, &manifest, "postgres")?;

    let config_after = toml::from_str::<toml::Value>(&fs::read_to_string(&config)?)?;
    assert!(config_after["databases"].get("local").is_some());
    assert!(config_after["databases"].get("remote").is_none());
    let source_after = fs::read_to_string(&source)?;
    assert!(!source_after.contains("database::postgres::PostgresProvider"));
    assert!(source_after.contains("database::sqlite::SqliteProvider"));
    let manifest_after = toml::from_str::<toml::Value>(&fs::read_to_string(&manifest)?)?;
    let features = manifest_after["dependencies"]["axvora"]["features"]
        .as_array()
        .ok_or("facade features array missing")?;
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("api"))
    );
    assert!(
        !features
            .iter()
            .any(|feature| feature.as_str() == Some("postgres-migrations"))
    );
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("sqlite-migrations"))
    );
    let before_repeat = [fs::read(&manifest)?, fs::read(&source)?, fs::read(&config)?];
    let repeated = remove_database_provider(&config, &manifest, "postgres")?;
    assert!(repeated.contains("already absent"));
    assert_eq!(fs::read(&manifest)?, before_repeat[0]);
    assert_eq!(fs::read(&source)?, before_repeat[1]);
    assert_eq!(fs::read(&config)?, before_repeat[2]);
    Ok(())
}

#[test]
fn provider_removal_refuses_while_an_instance_still_uses_it()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "remote",
        Some("postgres"),
        Some("postgres://db.example/app"),
        None,
    )?;
    let before = [fs::read(&manifest)?, fs::read(&config)?];

    let error = match remove_database_provider(&config, &manifest, "postgres") {
        Ok(_) => return Err("provider removal accepted a configured instance".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("still uses `postgres`"),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(manifest)?, before[0]);
    assert_eq!(fs::read(config)?, before[1]);
    Ok(())
}

#[test]
fn provider_removal_resolves_preexisting_database_provider_urls()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = manifest
        .parent()
        .ok_or("project has no parent")?
        .join("src/lib.rs");
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    let config_before = fs::read_to_string(&config)?;
    fs::write(
        &config,
        format!("{config_before}\n[databases.remote]\nurl = \"sqlite://remote.db?mode=rwc\"\n"),
    )?;
    remove_database(&config, &manifest, "local")?;
    let before = [fs::read(&manifest)?, fs::read(&source)?, fs::read(&config)?];

    let error = match remove_database_provider(&config, &manifest, "sqlite") {
        Ok(_) => return Err("provider removal accepted a pre-existing SQLite instance".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("database instance `remote` still uses `sqlite`"),
        "{error}"
    );
    assert_eq!(fs::read(manifest)?, before[0]);
    assert_eq!(fs::read(source)?, before[1]);
    assert_eq!(fs::read(config)?, before[2]);
    Ok(())
}

#[test]
fn provider_removal_refuses_to_delete_a_preexisting_registration()
-> Result<(), Box<dyn std::error::Error>> {
    let source_with_registration = LIB.replace(
        "    let builder = resources::register(builder);",
        "    let builder = builder.register_database_provider(database::postgres::PostgresProvider)?;\n    let builder = resources::register(builder);",
    )
    .replace("use axvora::{", "use axvora::{database, ");
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = directory.path().join("src/lib.rs");
    fs::write(&source, source_with_registration)?;
    add_database(
        &config,
        &manifest,
        "remote",
        Some("postgres"),
        Some("postgres://db.example/app"),
        None,
    )?;
    remove_database(&config, &manifest, "remote")?;
    let before = [fs::read(&manifest)?, fs::read(&source)?];

    let error = match remove_database_provider(&config, &manifest, "postgres") {
        Ok(_) => return Err("provider removal deleted a pre-existing registration".into()),
        Err(error) => error,
    };

    assert!(
        error.contains("developer-owned"),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read(manifest)?, before[0]);
    assert_eq!(fs::read(source)?, before[1]);
    Ok(())
}

#[test]
fn provider_removal_restores_a_string_dependency_baseline() -> Result<(), Box<dyn std::error::Error>>
{
    let string_manifest = MANIFEST.replace(
        "axvora = { path = \"/tmp/axvora\", features = [\"api\"] }",
        "axvora = \"0.2.2\"",
    );
    let (_directory, manifest, config) = project(&string_manifest, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;
    remove_database(&config, &manifest, "local")?;

    remove_database_provider(&config, &manifest, "sqlite")?;

    let manifest_after = fs::read_to_string(manifest)?;
    assert!(manifest_after.contains("axvora = \"0.2.2\""));
    assert!(!manifest_after.contains("sqlite-migrations"));
    assert!(!manifest_after.contains("database-providers"));
    Ok(())
}
