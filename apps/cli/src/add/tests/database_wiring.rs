use super::*;

#[test]
fn registers_the_database_provider_in_the_application_source()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = directory.path().join("src");
    let lib = source.join("lib.rs");

    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://demo.db?mode=rwc"),
        None,
    )?;

    let output = fs::read_to_string(&lib)?;
    assert!(output.contains("use axvora::{database,"), "{output}");
    assert!(
        output.contains("register_database_provider(database::sqlite::SqliteProvider)"),
        "{output}"
    );
    Ok(())
}

#[test]
fn database_provider_registrations_are_additive_deterministic_and_idempotent()
-> Result<(), Box<dyn std::error::Error>> {
    let postgres_then_sqlite = wire_database_provider(LIB, "postgres")?;
    let postgres_then_sqlite = wire_database_provider(&postgres_then_sqlite, "sqlite")?;
    let sqlite_then_postgres = wire_database_provider(LIB, "sqlite")?;
    let sqlite_then_postgres = wire_database_provider(&sqlite_then_postgres, "postgres")?;

    assert_eq!(postgres_then_sqlite, sqlite_then_postgres);
    assert_eq!(
        postgres_then_sqlite
            .matches("register_database_provider(database::sqlite::SqliteProvider)")
            .count(),
        1
    );
    assert_eq!(
        postgres_then_sqlite
            .matches("register_database_provider(database::postgres::PostgresProvider)")
            .count(),
        1
    );
    assert_eq!(
        wire_database_provider(&postgres_then_sqlite, "sqlite")?,
        postgres_then_sqlite
    );
    Ok(())
}

#[test]
fn database_provider_registration_refuses_custom_or_ambiguous_source_wiring()
-> Result<(), Box<dyn std::error::Error>> {
    let custom = LIB.replace(
        "let builder = AxvoraBuilder::new().configuration(config)?;",
        "let builder = AxvoraBuilder::new().configuration(config)?;\n    register_database_provider(custom_provider)?;",
    );
    assert!(wire_database_provider(&custom, "sqlite").is_err());

    let ambiguous = format!("{LIB}\n{LIB}");
    assert!(wire_database_provider(&ambiguous, "sqlite").is_err());
    Ok(())
}

#[test]
fn add_database_keeps_both_providers_in_either_install_order()
-> Result<(), Box<dyn std::error::Error>> {
    fn install(order: [&str; 2]) -> Result<String, Box<dyn std::error::Error>> {
        let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
        for provider in order {
            let (name, url) = match provider {
                "sqlite" => ("local", "sqlite://local.db?mode=rwc"),
                "postgres" => ("remote", "postgres://localhost/app"),
                _ => return Err("test provider is not supported".into()),
            };
            add_database(&config, &manifest, name, Some(provider), Some(url), None)?;
        }
        Ok(fs::read_to_string(directory.path().join("src/lib.rs"))?)
    }

    let sqlite_then_postgres = install(["sqlite", "postgres"])?;
    let postgres_then_sqlite = install(["postgres", "sqlite"])?;
    assert_eq!(sqlite_then_postgres, postgres_then_sqlite);
    assert!(sqlite_then_postgres.contains("database::postgres::PostgresProvider"));
    assert!(sqlite_then_postgres.contains("database::sqlite::SqliteProvider"));
    Ok(())
}
