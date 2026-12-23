use super::*;

#[test]
fn stdout_output_treats_broken_pipe_as_normal_termination() {
    let result = super::super::output::stdout_write_to(&mut BrokenPipeWriter, "output", true);

    assert!(result.is_ok());
}

#[test]
fn stdout_output_flushes_before_returning() {
    let result =
        super::super::output::stdout_write_to(&mut BrokenPipeOnFlushWriter, "output", true);

    assert!(result.is_ok());
}

#[test]
fn terminal_output_escapes_control_characters() {
    assert_eq!(terminal_safe("plain text"), "plain text");
    let escaped = terminal_safe("\x1b[31mred\x1b[0m\r");
    assert!(escaped.contains("red"));
    assert!(!escaped.chars().any(char::is_control));
}

#[test]
fn doctor_accepts_json_and_a_custom_configuration_path() {
    assert!(
        Cli::try_parse_from(["axvora", "doctor", "--json", "--file", "config/local.toml",]).is_ok()
    );
}

#[test]
fn parses_development_workspace_options() {
    assert!(Cli::try_parse_from(["axvora", "dev"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "dev", "--interval-ms", "250"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "dev", "--bin", "app"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "dev",
            "--debounce-ms",
            "150",
            "--ignore",
            "generated",
            "--ignore",
            "src/snapshots",
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["axvora", "dev", "--interval-ms", "10"]).is_err());
    assert!(Cli::try_parse_from(["axvora", "dev", "--debounce-ms", "10001"]).is_err());
}

#[test]
fn parses_add_database_options() {
    assert!(Cli::try_parse_from(["axvora", "add", "database"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "add",
            "database",
            "--name",
            "main",
            "--provider",
            "postgres",
            "--url",
            "${DATABASE_URL}",
            "--service",
            "orders",
        ])
        .is_ok()
    );
}

#[test]
fn parses_test_and_build_workflow_commands() {
    assert!(Cli::try_parse_from(["axvora", "test"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "test", "--package", "orders"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "build"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "build",
            "--package",
            "orders",
            "--bin",
            "server",
            "--release",
        ])
        .is_ok()
    );
}

#[cfg(feature = "crypto-config")]
#[test]
fn parses_crypto_status_options() {
    assert!(Cli::try_parse_from(["axvora", "crypto", "status"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "crypto",
            "status",
            "--file",
            "config/app.toml",
            "--profile",
            "production",
            "--inventory",
            "crypto-inventory.json",
            "--json",
        ])
        .is_ok()
    );
}

#[test]
fn parses_deployment_artifact_options() {
    assert!(Cli::try_parse_from(["axvora", "deploy", "dockerfile"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "deploy",
            "dockerfile",
            "--output",
            "deploy/Dockerfile",
            "--bin",
            "sales-api",
            "--port",
            "8080",
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["axvora", "deploy", "dockerfile", "--port", "70000"]).is_err());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "deploy",
            "container",
            "--tag",
            "registry.example.com/team/app:1.2.3",
            "--build",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "axvora",
            "deploy",
            "compose",
            "--service",
            "postgres",
            "--service",
            "redis",
            "--output",
            "compose.yaml",
            "--port",
            "8080",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "axvora",
            "deploy",
            "native",
            "--package",
            "orders",
            "--bin",
            "orders-api",
            "--output",
            "dist/orders-api",
            "--dry-run",
            "--json",
        ])
        .is_ok()
    );
}

#[test]
fn parses_resource_scaffolding_and_dry_run() {
    assert!(Cli::try_parse_from(["axvora", "resource", "scaffold", "accounts"]).is_ok());
    assert!(
        Cli::try_parse_from(["axvora", "resource", "scaffold", "accounts", "--dry-run"]).is_ok()
    );
}

#[test]
fn parses_local_api_requests_and_requires_replay_confirmation() {
    assert!(
        Cli::try_parse_from([
            "axvora",
            "api",
            "request",
            "POST",
            "http://127.0.0.1:3000/accounts",
            "--body-file",
            "payload.json",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "axvora",
            "api",
            "request",
            "POST",
            "http://127.0.0.1:3000/accounts",
            "--body",
            r#"{"name":"Example"}"#,
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["axvora", "api", "replay", "123"]).is_err());
    assert!(Cli::try_parse_from(["axvora", "api", "replay", "123", "--confirm"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "api",
            "test-draft",
            "123",
            "--path",
            "/accounts",
            "--expect-status",
            "201",
            "--confirm",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "axvora",
            "api",
            "test-draft",
            "123",
            "--path",
            "/accounts",
            "--expect-status",
            "201",
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "axvora",
            "api",
            "test-draft",
            "123",
            "--path",
            "/accounts",
            "--expect-status",
            "600",
            "--confirm",
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["axvora", "api", "openapi", "--output", "api.json"]).is_ok());
}

#[test]
fn doctor_reports_manifest_configuration_and_service_graph() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\n")
        .unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.join("axvora.toml"),
        "[application]\nname = \"shop\"\nenvironment = \"development\"\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let report = doctor_report(root, &root.join("axvora.toml"));

    assert_eq!(report["ok"], true);
    assert_eq!(report["application"]["name"], "shop");
    assert_eq!(report["services"]["count"], 0);
}

#[test]
fn doctor_reports_invalid_configuration_without_echoing_file_contents() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\n")
        .unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.join("axvora.toml"),
        "not valid toml = \"private-marker\"",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let report = doctor_report(root, &root.join("axvora.toml"));
    let output = report.to_string();

    assert_eq!(report["ok"], false);
    assert!(report["checks"].as_array().is_some_and(|checks| {
        checks.iter().any(|check| {
            check["name"] == "application-config"
                && check["status"] == "failed"
                && check["remediation"]
                    .as_str()
                    .is_some_and(|remediation| remediation.contains("axvora config check"))
        })
    }));
    assert!(!output.contains("private-marker"));
}

#[test]
fn doctor_reports_remediation_for_every_failure() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    let report = doctor_report(root, &root.join("axvora.toml"));
    assert_eq!(report["ok"], false);
    let checks = report["checks"]
        .as_array()
        .unwrap_or_else(|| panic!("checks array"));
    assert!(!checks.is_empty());
    for check in checks {
        if check["status"] == "failed" {
            assert!(
                check["remediation"]
                    .as_str()
                    .is_some_and(|remediation| !remediation.trim().is_empty()),
                "{check}"
            );
        }
    }
}

#[test]
fn service_scaffold_creates_crate_and_preserves_application_config() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.join("axvora.toml"),
        "# keep this comment\n[application]\nname = \"shop\"\nenvironment = \"test\"\n\n[databases.users]\nurl = \"sqlite::memory:\"\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let service = scaffold_service(root, "user-accounts")
        .unwrap_or_else(|error| panic!("scaffold should succeed: {error}"));
    assert!(service.join("Cargo.toml").is_file());
    assert!(service.join("service.toml").is_file());
    assert!(service.join("src/lib.rs").is_file());

    let workspace: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default())
            .unwrap_or_else(|error| panic!("valid workspace TOML: {error}"));
    assert_eq!(
        workspace["workspace"]["members"][0].as_str(),
        Some("services/user-accounts")
    );

    let config_source = fs::read_to_string(root.join("axvora.toml")).unwrap_or_default();
    assert!(config_source.contains("# keep this comment"));
    let config: toml::Value = toml::from_str(&config_source)
        .unwrap_or_else(|error| panic!("valid application TOML: {error}"));
    assert_eq!(config["application"]["name"].as_str(), Some("shop"));
    assert_eq!(
        config["services"]["user-accounts"]["enabled"].as_bool(),
        Some(true)
    );
    assert_eq!(
        config["databases"]["users"]["url"].as_str(),
        Some("sqlite::memory:")
    );
}

#[test]
fn service_scaffold_refuses_invalid_or_existing_targets_without_overwriting() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(scaffold_service(root, "../escape").is_err());
    assert!(!root.join("services").exists());

    scaffold_service(root, "accounts").unwrap_or_else(|error| panic!("{error}"));
    let existing_source =
        fs::read_to_string(root.join("services/accounts/src/lib.rs")).unwrap_or_default();
    assert!(scaffold_service(root, "accounts").is_err());
    assert_eq!(
        fs::read_to_string(root.join("services/accounts/src/lib.rs")).unwrap_or_default(),
        existing_source
    );
}

#[test]
fn service_scaffold_validates_configs_before_creating_files() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    let cargo = "[workspace]\nresolver = \"2\"\nmembers = []\n";
    fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("axvora.toml"), "application = false\n")
        .unwrap_or_else(|error| panic!("{error}"));

    assert!(scaffold_service(root, "accounts").is_err());
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
        cargo
    );
    assert!(!root.join("services").exists());
}

#[test]
fn service_scaffold_preserves_preexisting_temporary_files() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    let cargo = "[workspace]\nresolver = \"2\"\nmembers = []\n";
    fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
    let temporary = root.join(format!(".Cargo.toml.{}.tmp", std::process::id()));
    fs::write(&temporary, "user-owned temporary file").unwrap_or_else(|error| panic!("{error}"));

    assert!(scaffold_service(root, "accounts").is_ok());
    assert_eq!(
        fs::read_to_string(&temporary).unwrap_or_default(),
        "user-owned temporary file"
    );
    assert!(
        fs::read_to_string(root.join("Cargo.toml"))
            .unwrap_or_default()
            .contains("services/accounts")
    );
    assert!(root.join("services/accounts/src/lib.rs").is_file());
    assert!(root.join("axvora.toml").is_file());
}

#[cfg(unix)]
#[test]
fn service_scaffold_refuses_a_symlinked_services_directory() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path().join("workspace");
    let outside = directory.path().join("outside");
    fs::create_dir(&root).unwrap_or_else(|error| panic!("{error}"));
    fs::create_dir(&outside).unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    symlink(&outside, root.join("services")).unwrap_or_else(|error| panic!("{error}"));

    assert!(scaffold_service(&root, "accounts").is_err());
    assert!(!outside.join("accounts").exists());
    assert!(!root.join("axvora.toml").exists());
}

#[test]
fn parses_service_scaffold_command() {
    assert!(Cli::try_parse_from(["axvora", "service", "scaffold", "accounts"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "axvora",
            "service",
            "extract",
            "accounts",
            "--output",
            "/tmp/accounts-extracted",
            "--dry-run"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["axvora", "service", "disable", "accounts"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "service", "enable", "accounts"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "service", "remove", "accounts"]).is_ok());
    assert!(Cli::try_parse_from(["axvora", "service", "remove", "accounts", "--confirm"]).is_ok());
}

#[test]
fn parses_config_profile_override() {
    assert!(Cli::try_parse_from(["axvora", "config", "check", "--profile", "production"]).is_ok());
}

#[test]
fn parses_bounded_database_row_browsing_command() {
    assert!(
        Cli::try_parse_from([
            "axvora", "db", "rows", "primary", "--table", "accounts", "--limit", "10", "--offset",
            "5", "--json"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["axvora", "db", "rows", "primary"]).is_err());
}
