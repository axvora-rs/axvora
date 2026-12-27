//! Opt-in generated-application PostgreSQL composition acceptance.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[path = "workbench_postgres/lifecycle.rs"]
mod lifecycle;
#[path = "workbench_postgres/provider_orders.rs"]
mod provider_orders;
#[path = "workbench_postgres/support.rs"]
mod support;

use support::{ChildGuard, free_address, run_cargo, run_cli, wait_for_database, wait_for_http};

#[test]
#[ignore = "opt-in; requires AXVORA_TEST_POSTGRES_URL for a disposable PostgreSQL container"]
fn workbench_postgres_composition_acceptance() {
    let database_url = std::env::var("AXVORA_TEST_POSTGRES_URL").unwrap_or_else(|_| {
        panic!("AXVORA_TEST_POSTGRES_URL must point to a disposable PostgreSQL container")
    });
    assert!(database_url.starts_with("postgres://") || database_url.starts_with("postgresql://"));

    let axvora_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI must be nested in the AXVORA workspace"));
    let cli = PathBuf::from(env!("CARGO_BIN_EXE_axvora"));
    let workspace = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let project = workspace.path().join("postgres-composition");
    let target_dir = workspace.path().join("cargo-target");
    let framework_dependency = axvora_root.join("crates/axvora");

    run_cli(
        &cli,
        workspace.path(),
        &target_dir,
        &["new", "postgres-composition", "--directory", "."],
        None,
    );
    assert!(
        project.join("axvora.toml").is_file(),
        "generated project did not contain axvora.toml"
    );
    run_cli(
        &cli,
        &project,
        &target_dir,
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
            project
                .join("axvora.toml")
                .to_str()
                .unwrap_or("invalid path"),
            "--manifest",
            project
                .join("Cargo.toml")
                .to_str()
                .unwrap_or("invalid path"),
        ],
        Some(&database_url),
    );
    run_cli(
        &cli,
        &project,
        &target_dir,
        &[
            "add",
            "database",
            "--name",
            "analytics",
            "--provider",
            "postgres",
            "--url",
            "${AXVORA_TEST_POSTGRES_URL}",
            "--file",
            project
                .join("axvora.toml")
                .to_str()
                .unwrap_or("invalid path"),
            "--manifest",
            project
                .join("Cargo.toml")
                .to_str()
                .unwrap_or("invalid path"),
        ],
        Some(&database_url),
    );
    let config_path = project.join("axvora.toml");
    let config = fs::read_to_string(&config_path)
        .unwrap_or_else(|error| panic!("read generated database configuration: {error}"));
    let configured_url = "url = \"${AXVORA_TEST_POSTGRES_URL}\"";
    assert!(
        config.contains(configured_url),
        "database URL is not an environment reference"
    );
    fs::write(
        &config_path,
        config.replace(
            configured_url,
            "url = \"${AXVORA_TEST_POSTGRES_URL}\"\ntls_mode = \"disabled\"",
        ),
    )
    .unwrap_or_else(|error| panic!("set explicit local PostgreSQL TLS mode: {error}"));
    wait_for_database(&cli, &project, &target_dir, &database_url);
    let schema = run_cli(
        &cli,
        &project,
        &target_dir,
        &[
            "db",
            "schema",
            "remote",
            "--file",
            config_path.to_str().unwrap_or("invalid path"),
            "--json",
        ],
        Some(&database_url),
    );
    let schema: serde_json::Value = serde_json::from_str(&schema)
        .unwrap_or_else(|error| panic!("parse PostgreSQL schema report: {error}"));
    assert_eq!(schema["database"], "remote");
    assert_eq!(schema["provider"], "postgres");
    assert!(schema["tables"].as_array().is_some());

    let service = "postgres-composition";
    let migration_dir = project.join("services").join(service).join("migrations");
    lifecycle::verify_migration_lifecycle(
        &cli,
        &project,
        &target_dir,
        &config_path,
        &database_url,
        service,
        &migration_dir,
    );
    let source = fs::read_to_string(project.join("src/lib.rs"))
        .unwrap_or_else(|error| panic!("read generated application: {error}"));
    assert!(source.contains("database::postgres::PostgresProvider"));
    assert_eq!(
        source
            .matches("database::postgres::PostgresProvider")
            .count(),
        1,
        "multiple PostgreSQL instances must share one provider registration"
    );
    let manifest = fs::read_to_string(project.join("Cargo.toml"))
        .unwrap_or_else(|error| panic!("read generated Cargo manifest: {error}"));
    assert!(manifest.contains("postgres-migrations"));
    assert!(manifest.contains(&framework_dependency.to_string_lossy().to_string()));

    run_cargo(
        &project,
        &target_dir,
        &database_url,
        &["build", "--offline"],
    );

    let address = free_address();
    let executable = target_dir.join("debug").join("postgres-composition");
    let log_file = fs::File::create(workspace.path().join("application.log"))
        .unwrap_or_else(|error| panic!("create application log: {error}"));
    let child = Command::new(executable)
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("AXVORA_ENV", "development")
        .env("AXVORA_LISTEN_ADDR", address.to_string())
        .env("AXVORA_TEST_POSTGRES_URL", &database_url)
        .stdout(Stdio::from(log_file.try_clone().unwrap_or_else(|error| {
            panic!("clone application log: {error}")
        })))
        .stderr(Stdio::from(log_file))
        .spawn()
        .unwrap_or_else(|error| panic!("start generated application: {error}"));
    let mut child = ChildGuard(child);
    let response = wait_for_http(
        &mut child.0,
        address,
        &workspace.path().join("application.log"),
        &database_url,
    );
    let sanitized = response.replace(&database_url, "<redacted-postgres-url>");
    assert!(sanitized.starts_with("HTTP/1.1 200"), "{sanitized}");
    assert!(
        sanitized.contains("postgres-composition is running"),
        "{sanitized}"
    );

    provider_orders::assert_both_provider_install_orders(
        &cli,
        workspace.path(),
        &target_dir,
        &database_url,
    );

    lifecycle::verify_removal_preserves_data(
        &cli,
        workspace.path(),
        &project,
        &target_dir,
        &database_url,
    );
}
