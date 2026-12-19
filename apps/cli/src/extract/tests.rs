use std::{fs, path::Path};

use super::extract_service;

fn workspace(descriptor: &str, configuration: &str) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI manifest must be in the AXVORA workspace"));
    fs::write(
            directory.path().join("Cargo.toml"),
            "[workspace]\nresolver = '3'\nmembers = []\n[workspace.package]\nversion = '0.1.0'\nedition = '2024'\nlicense = 'Apache-2.0'\nrust-version = '1.94'\n[workspace.dependencies]\nasync-trait = '0.1'\n",
        )
        .unwrap_or_else(|error| panic!("write workspace manifest: {error}"));
    fs::write(directory.path().join("axvora.toml"), configuration)
        .unwrap_or_else(|error| panic!("write app configuration: {error}"));
    let service = directory.path().join("services/catalog");
    fs::create_dir_all(service.join("src"))
        .unwrap_or_else(|error| panic!("create service source: {error}"));
    let service_manifest = format!(
        "[package]\nname = 'axvora-service-catalog'\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\nrust-version.workspace = true\n[dependencies]\nasync-trait.workspace = true\naxvora = {{ path = {:?} }}\n[lints]\nworkspace = true\n",
        source_root.join("crates/axvora").to_string_lossy()
    );
    fs::write(service.join("Cargo.toml"), service_manifest)
        .unwrap_or_else(|error| panic!("write service Cargo manifest: {error}"));
    fs::write(service.join("service.toml"), descriptor)
        .unwrap_or_else(|error| panic!("write service descriptor: {error}"));
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/service-lib.rs"),
        service.join("src/lib.rs"),
    )
    .unwrap_or_else(|error| panic!("copy fixture service source: {error}"));
    directory
}

#[test]
fn default_action_is_a_plan_and_confirmed_extraction_preserves_the_source() {
    let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let source = workspace(
        include_str!("../../tests/fixtures/service.toml"),
        "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
    );
    let output = output_parent.path().join("catalog-extracted");
    let plan = extract_service(source.path(), "catalog", &output, false)
        .unwrap_or_else(|error| panic!("plan should succeed: {error}"));
    assert!(plan.contains("No workspace or source configuration will change"));
    assert!(!output.exists());

    let source_before = fs::read(source.path().join("services/catalog/src/lib.rs"))
        .unwrap_or_else(|error| panic!("read service source: {error}"));
    let result = extract_service(source.path(), "catalog", &output, true)
        .unwrap_or_else(|error| panic!("extraction should succeed: {error}"));
    assert!(result.contains("extracted `catalog`"));
    assert!(output.join("Cargo.toml").is_file());
    assert!(output.join("axvora.toml").is_file());
    assert!(output.join("service.toml").is_file());
    assert!(output.join("src/lib.rs").is_file());
    assert!(output.join("src/bin/axvora-extracted.rs").is_file());
    assert!(
        fs::read_to_string(output.join("src/bin/axvora-extracted.rs"))
            .unwrap_or_default()
            .contains("let mut host = AxvoraBuilder::new()")
    );
    assert_eq!(
        fs::read(source.path().join("services/catalog/src/lib.rs"))
            .unwrap_or_else(|error| panic!("read original service source: {error}")),
        source_before
    );
}

#[test]
fn refuses_existing_outputs_and_services_with_local_dependencies() {
    let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let source = workspace(
        include_str!("../../tests/fixtures/service.toml"),
        "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
    );
    let existing = output_parent.path().join("existing");
    fs::create_dir(&existing).unwrap_or_else(|error| panic!("create output: {error}"));
    assert!(extract_service(source.path(), "catalog", &existing, true).is_err());

    let dependent = workspace(
        "id = 'catalog'\nversion = '0.1.0'\ndependencies = [{ service = 'orders', optional = false }]\nrequired_capabilities = []\noptional_capabilities = []\ndatabases = []\n[[routes]]\nmethod = 'GET'\npath = '/catalog'\n",
        "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
    );
    let output = output_parent.path().join("blocked");
    let result = extract_service(dependent.path(), "catalog", &output, true);
    assert!(result.is_err());
    assert!(!output.exists());
}

#[test]
fn extraction_rewrites_database_urls_to_secret_environment_references() {
    let source = workspace(
        include_str!("../../tests/fixtures/service.toml"),
        "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\ndatabases = ['users']\n[databases.users]\ndriver = 'postgres'\nurl = 'postgres://private-user:must-not-copy@example.test/users'\nmax_connections = 7\n",
    );
    let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let output = output_parent.path().join("catalog-extracted");
    extract_service(source.path(), "catalog", &output, true)
        .unwrap_or_else(|error| panic!("database extraction should succeed: {error}"));

    let config = fs::read_to_string(output.join("axvora.toml"))
        .unwrap_or_else(|error| panic!("read extracted config: {error}"));
    let cargo = fs::read_to_string(output.join("Cargo.toml"))
        .unwrap_or_else(|error| panic!("read extracted manifest: {error}"));
    let manifest: toml::Value =
        toml::from_str(&cargo).unwrap_or_else(|error| panic!("parse extracted manifest: {error}"));
    let readme = fs::read_to_string(output.join("EXTRACTION.md"))
        .unwrap_or_else(|error| panic!("read extraction notes: {error}"));
    assert!(config.contains("${AXVORA_CATALOG_USERS_DATABASE_URL}"));
    assert!(config.contains("max_connections = 7"));
    assert!(cargo.contains("features = [\"postgres\"]"));
    assert!(
        manifest
            .get("dependencies")
            .and_then(|dependencies| dependencies.get("axvora"))
            .and_then(|axvora| axvora.get("features"))
            .is_some()
    );
    assert!(readme.contains("AXVORA_CATALOG_USERS_DATABASE_URL"));
    for contents in [&config, &cargo, &readme] {
        assert!(!contents.contains("private-user"));
        assert!(!contents.contains("must-not-copy"));
    }
}
