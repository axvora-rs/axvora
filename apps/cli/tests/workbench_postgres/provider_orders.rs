use std::{fs, path::Path};

use super::support::{run_cargo, run_cli};

pub(super) fn assert_both_provider_install_orders(
    cli: &Path,
    workspace: &Path,
    target_dir: &Path,
    database_url: &str,
) {
    for (name, first_provider) in [
        ("sqlite-then-postgres", "sqlite"),
        ("postgres-then-sqlite", "postgres"),
    ] {
        build_two_provider_project(
            cli,
            workspace,
            target_dir,
            database_url,
            name,
            first_provider,
        );
    }
}

fn build_two_provider_project(
    cli: &Path,
    workspace: &Path,
    target_dir: &Path,
    database_url: &str,
    name: &str,
    first_provider: &str,
) {
    let project = workspace.join(name);
    run_cli(
        cli,
        workspace,
        target_dir,
        &["new", name, "--directory", "."],
        None,
    );
    let config_path = project.join("axvora.toml");
    let manifest_path = project.join("Cargo.toml");
    let existing_config = fs::read_to_string(&config_path)
        .unwrap_or_else(|error| panic!("read `{name}` config before adoption: {error}"));
    fs::write(
        &config_path,
        format!(
            "{existing_config}\n[databases.remote]\nurl = \"${{AXVORA_TEST_POSTGRES_URL}}\"\ntls_mode = \"disabled\"\n"
        ),
    )
    .unwrap_or_else(|error| panic!("prepare `{name}` PostgreSQL config for adoption: {error}"));
    let providers = if first_provider == "sqlite" {
        ["sqlite", "postgres"]
    } else {
        ["postgres", "sqlite"]
    };
    for provider in providers {
        let (instance, url) = if provider == "sqlite" {
            ("local", "sqlite://workbench.db?mode=rwc")
        } else {
            ("remote", "${AXVORA_TEST_POSTGRES_URL}")
        };
        let config_arg = config_path.to_str().unwrap_or("invalid path");
        let manifest_arg = manifest_path.to_str().unwrap_or("invalid path");
        let mut args = vec![
            "add",
            "database",
            "--name",
            instance,
            "--provider",
            provider,
            "--url",
            url,
            "--file",
            config_arg,
            "--manifest",
            manifest_arg,
        ];
        if provider == "postgres" {
            args.push("--adopt-existing");
        }
        run_cli(
            cli,
            &project,
            target_dir,
            &args,
            (provider == "postgres").then_some(database_url),
        );
    }

    let before_config = fs::read_to_string(&config_path)
        .unwrap_or_else(|error| panic!("read `{name}` config before repeat: {error}"));
    let before_manifest = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("read `{name}` manifest before repeat: {error}"));
    let source_path = project.join("src/lib.rs");
    let before_source = fs::read_to_string(&source_path)
        .unwrap_or_else(|error| panic!("read `{name}` source before repeat: {error}"));
    run_cli(
        cli,
        &project,
        target_dir,
        &[
            "add",
            "database",
            "--name",
            "remote",
            "--provider",
            "postgres",
            "--url",
            "${AXVORA_TEST_POSTGRES_URL}",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--manifest",
            manifest_path.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    assert_eq!(
        fs::read_to_string(&config_path)
            .unwrap_or_else(|error| panic!("read `{name}` config after repeat: {error}")),
        before_config,
        "repeating PostgreSQL installation changed `{name}` config"
    );
    assert_eq!(
        fs::read_to_string(&manifest_path)
            .unwrap_or_else(|error| panic!("read `{name}` manifest after repeat: {error}")),
        before_manifest,
        "repeating PostgreSQL installation changed `{name}` manifest"
    );
    assert_eq!(
        fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("read `{name}` source after repeat: {error}")),
        before_source,
        "repeating PostgreSQL installation changed `{name}` source"
    );
    let source = fs::read_to_string(project.join("src/lib.rs"))
        .unwrap_or_else(|error| panic!("read `{name}` source: {error}"));
    assert!(source.contains("database::postgres::PostgresProvider"));
    assert!(source.contains("database::sqlite::SqliteProvider"));
    run_cargo(&project, target_dir, database_url, &["build", "--offline"]);

    let (removed, retained, removed_provider, retained_provider) = if first_provider == "sqlite" {
        ("local", "remote", "sqlite", "postgres")
    } else {
        ("remote", "local", "postgres", "sqlite")
    };
    run_cli(
        cli,
        &project,
        target_dir,
        &[
            "remove",
            "database",
            removed,
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--manifest",
            manifest_path.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    run_cli(
        cli,
        &project,
        target_dir,
        &[
            "remove",
            "database-provider",
            removed_provider,
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--manifest",
            manifest_path.to_str().unwrap_or("invalid path"),
        ],
        Some(database_url),
    );
    let config = fs::read_to_string(&config_path)
        .unwrap_or_else(|error| panic!("read `{name}` config after provider removal: {error}"));
    assert!(config.contains(&format!("[databases.{retained}]")));
    assert!(!config.contains(&format!("[databases.{removed}]")));
    let source = fs::read_to_string(project.join("src/lib.rs"))
        .unwrap_or_else(|error| panic!("read `{name}` source after provider removal: {error}"));
    let removed_registration = if removed_provider == "postgres" {
        "database::postgres::PostgresProvider"
    } else {
        "database::sqlite::SqliteProvider"
    };
    let retained_registration = if retained_provider == "postgres" {
        "database::postgres::PostgresProvider"
    } else {
        "database::sqlite::SqliteProvider"
    };
    assert!(!source.contains(removed_registration));
    assert!(source.contains(retained_registration));
    let manifest = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("read `{name}` manifest after provider removal: {error}"));
    let removed_feature = if removed_provider == "postgres" {
        "postgres-migrations"
    } else {
        "sqlite-migrations"
    };
    let retained_feature = if retained_provider == "postgres" {
        "postgres-migrations"
    } else {
        "sqlite-migrations"
    };
    assert!(!manifest.contains(removed_feature));
    assert!(manifest.contains(retained_feature));
    run_cargo(&project, target_dir, database_url, &["build", "--offline"]);
}
