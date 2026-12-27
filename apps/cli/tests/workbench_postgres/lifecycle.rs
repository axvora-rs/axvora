use std::{fs, path::Path};

use super::support::run_cli;

pub(super) fn verify_migration_lifecycle(
    cli: &Path,
    project: &Path,
    target_dir: &Path,
    config_path: &Path,
    database_url: &str,
    service: &str,
    migration_dir: &Path,
) {
    run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "migration",
            "create",
            "create_probe",
            "--service",
            service,
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--directory",
            migration_dir.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let migration_files = fs::read_dir(migration_dir)
        .unwrap_or_else(|error| panic!("read generated migration files: {error}"))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("read generated migration entry: {error}"))
                .path()
        })
        .collect::<Vec<_>>();
    let up = migration_files
        .iter()
        .find(|path| path.to_string_lossy().ends_with(".up.sql"))
        .unwrap_or_else(|| panic!("migration create did not make an up file"));
    let down = migration_files
        .iter()
        .find(|path| path.to_string_lossy().ends_with(".down.sql"))
        .unwrap_or_else(|| panic!("migration create did not make a down file"));
    fs::write(
        up,
        "CREATE TABLE module_probe (id BIGINT PRIMARY KEY, label TEXT NOT NULL);\nINSERT INTO module_probe VALUES (1, 'postgres lifecycle');\n",
    )
    .unwrap_or_else(|error| panic!("write disposable PostgreSQL up migration: {error}"));
    fs::write(down, "DROP TABLE module_probe;\n")
        .unwrap_or_else(|error| panic!("write disposable PostgreSQL down migration: {error}"));
    run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "migrate",
            "--service",
            service,
            "--database",
            "remote",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--directory",
            migration_dir.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let rows = run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "rows",
            "remote",
            "--table",
            "module_probe",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--json",
        ],
        Some(database_url),
    );
    let rows: serde_json::Value = serde_json::from_str(&rows)
        .unwrap_or_else(|error| panic!("parse PostgreSQL row report: {error}"));
    assert_eq!(rows["provider"], "postgres");
    assert_eq!(rows["row_count"], 1);
    assert_eq!(rows["rows"][0]["label"], "postgres lifecycle");
    run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "migration",
            "rollback",
            "--service",
            service,
            "--database",
            "remote",
            "--to",
            "0",
            "--confirm",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--directory",
            migration_dir.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let schema = run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "schema",
            "remote",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--json",
        ],
        Some(database_url),
    );
    let schema: serde_json::Value = serde_json::from_str(&schema)
        .unwrap_or_else(|error| panic!("parse rolled-back PostgreSQL schema report: {error}"));
    assert!(
        schema["tables"]
            .as_array()
            .is_some_and(|tables| { tables.iter().all(|table| table["name"] != "module_probe") })
    );
}

pub(super) fn verify_removal_preserves_data(
    cli: &Path,
    workspace: &Path,
    project: &Path,
    target_dir: &Path,
    database_url: &str,
) {
    let config_path = project.join("axvora.toml");
    let migration_dir = project
        .join("services")
        .join("postgres-composition")
        .join("migrations");
    let service = "postgres-composition";
    run_cli(
        cli,
        project,
        target_dir,
        &[
            "db",
            "migrate",
            "--service",
            service,
            "--database",
            "remote",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--directory",
            migration_dir.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let config_after_runtime = fs::read_to_string(&config_path).unwrap_or_else(|error| {
        panic!("read config before restoring the recorded baseline: {error}")
    });
    fs::write(
        &config_path,
        config_after_runtime.replace("\ntls_mode = \"disabled\"", ""),
    )
    .unwrap_or_else(|error| panic!("restore test-owned TLS override before removal: {error}"));
    run_cli(
        cli,
        project,
        target_dir,
        &[
            "remove",
            "database",
            "remote",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--manifest",
            project
                .join("Cargo.toml")
                .to_str()
                .unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let remaining_config = fs::read_to_string(&config_path).unwrap_or_else(|error| {
        panic!("read config after removing one PostgreSQL instance: {error}")
    });
    assert!(remaining_config.contains("[databases.analytics]"));
    assert!(!remaining_config.contains("[databases.remote]"));

    let verification_config = workspace.join("external.toml");
    fs::write(
        &verification_config,
        "[application]\nname = \"external-check\"\nenvironment = \"development\"\n\
         [databases.remote]\nurl = \"${AXVORA_TEST_POSTGRES_URL}\"\ntls_mode = \"disabled\"\n",
    )
    .unwrap_or_else(|error| panic!("write external database verification config: {error}"));
    let schema = run_cli(
        cli,
        workspace,
        target_dir,
        &[
            "db",
            "schema",
            "remote",
            "--file",
            verification_config.to_str().unwrap_or("invalid path"),
            "--json",
        ],
        Some(database_url),
    );
    let schema: serde_json::Value = serde_json::from_str(&schema)
        .unwrap_or_else(|error| panic!("parse schema after database module removal: {error}"));
    assert!(
        schema["tables"]
            .as_array()
            .is_some_and(|tables| { tables.iter().any(|table| table["name"] == "module_probe") })
    );
}
