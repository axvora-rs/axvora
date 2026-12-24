use std::{fs, path::PathBuf};

use super::{AuthOptions, add_auth, add_database};

fn project(
    manifest: &str,
    config: &str,
) -> Result<(tempfile::TempDir, PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest_path = directory.path().join("Cargo.toml");
    let config_path = directory.path().join("axvora.toml");
    fs::write(&manifest_path, manifest)?;
    fs::write(&config_path, config)?;
    Ok((directory, manifest_path, config_path))
}

fn auth_project(
    manifest: &str,
    config: &str,
    lib: &str,
) -> Result<(tempfile::TempDir, PathBuf, PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let (directory, manifest_path, config_path) = project(manifest, config)?;
    let source = directory.path().join("src");
    fs::create_dir(&source)?;
    let lib_path = source.join("lib.rs");
    fs::write(&lib_path, lib)?;
    Ok((directory, manifest_path, config_path, lib_path))
}

const MANIFEST: &str = r#"[package]
name = "sales-api"
version = "0.1.0"
edition = "2024"

[dependencies]
axvora = { path = "/tmp/axvora", features = ["api"] }
"#;

const CONFIG: &str = r#"[application]
name = "sales-api"
environment = "development"

[services.sales-api]
enabled = true
"#;

const LIB: &str = r#"use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};

mod resources;

fn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {
    let builder = AxvoraBuilder::new().configuration(config)?;
    Ok(builder.build()?)
}
"#;

fn options() -> AuthOptions {
    AuthOptions {
        jwt: false,
        oidc: false,
        session: false,
        csrf: false,
        remove: false,
    }
}

fn features(manifest: &PathBuf) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(manifest)?)?;
    Ok(manifest["dependencies"]["axvora"]["features"]
        .as_array()
        .map(|features| {
            features
                .iter()
                .filter_map(|feature| feature.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default())
}

#[test]
fn adds_auth_features_module_and_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let mut options = options();
    options.session = true;
    options.csrf = true;
    let message = add_auth(&config, &manifest, &options)?;
    assert!(message.contains("deny by default"));

    let features = features(&manifest)?;
    for expected in ["api", "security", "session", "csrf"] {
        assert!(
            features.iter().any(|feature| feature == expected),
            "{expected}"
        );
    }
    let source = fs::read_to_string(&lib)?;
    assert!(source.contains("mod security; // axvora:auth"));
    assert!(source.contains("builder.security(security::layer()?)"));
    let module = fs::read_to_string(lib.parent().unwrap_or(&lib).join("security.rs"))?;
    assert!(module.contains("Outcome::deny"));
    assert!(module.contains("AXVORA_API_KEY"));
    Ok(())
}

#[test]
fn refuses_to_add_auth_twice() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, _lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    assert!(add_auth(&config, &manifest, &options()).is_err());
    Ok(())
}

#[test]
fn removal_reverts_managed_features_and_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    let mut remove = options();
    remove.remove = true;
    add_auth(&config, &manifest, &remove)?;

    assert!(
        !features(&manifest)?
            .iter()
            .any(|feature| feature == "security")
    );
    let source = fs::read_to_string(&lib)?;
    assert!(!source.contains("axvora:auth"));
    assert!(!lib.parent().unwrap_or(&lib).join("security.rs").exists());
    Ok(())
}

#[test]
fn removal_requires_existing_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, _lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let mut remove = options();
    remove.remove = true;
    assert!(add_auth(&config, &manifest, &remove).is_err());
    Ok(())
}

#[test]
fn rejects_a_source_tree_without_the_composition_seam() -> Result<(), Box<dyn std::error::Error>> {
    let lib = "fn main() {}\n";
    let (_directory, manifest, config, lib_path) = auth_project(MANIFEST, CONFIG, lib)?;
    assert!(add_auth(&config, &manifest, &options()).is_err());
    assert_eq!(fs::read_to_string(lib_path)?, lib);
    assert!(
        !features(&manifest)?
            .iter()
            .any(|feature| feature == "security")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn restores_the_manifest_when_the_library_cannot_be_written()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let original = fs::read_to_string(&manifest)?;
    let real = lib.with_extension("real");
    fs::rename(&lib, &real)?;
    std::os::unix::fs::symlink(&real, &lib)?;
    assert!(add_auth(&config, &manifest, &options()).is_err());
    assert_eq!(fs::read_to_string(&manifest)?, original);
    Ok(())
}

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
fn refuses_an_existing_database() -> Result<(), Box<dyn std::error::Error>> {
    let config = format!("{CONFIG}\n[databases.local]\nurl = \"sqlite://a.db\"\n");
    let (_directory, manifest, config) = project(MANIFEST, &config)?;
    let result = add_database(&config, &manifest, "local", None, None, None);
    assert!(result.is_err(), "duplicate database must fail");
    Ok(())
}

#[test]
fn refuses_a_provider_that_does_not_match_the_url() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let result = add_database(
        &config,
        &manifest,
        "local",
        Some("postgres"),
        Some("sqlite://a.db"),
        None,
    );
    assert!(result.is_err(), "mismatched provider must fail");
    Ok(())
}

#[test]
fn requires_a_provider_for_an_environment_reference() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let result = add_database(
        &config,
        &manifest,
        "main",
        None,
        Some("${DATABASE_URL}"),
        None,
    );
    assert!(
        result.is_err(),
        "environment URL without provider must fail"
    );
    Ok(())
}

#[test]
fn accepts_an_environment_reference_with_an_explicit_provider()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    add_database(
        &config,
        &manifest,
        "main",
        Some("postgres"),
        Some("${DATABASE_URL}"),
        None,
    )?;
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(&manifest)?)?;
    let features = manifest["dependencies"]["axvora"]["features"]
        .as_array()
        .ok_or("features array")?;
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("postgres-migrations"))
    );
    Ok(())
}

#[test]
fn refuses_an_unknown_service() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let result = add_database(&config, &manifest, "local", None, None, Some("missing"));
    assert!(result.is_err(), "unknown service must fail");
    Ok(())
}

#[test]
fn converts_a_string_dependency_to_a_feature_table() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_source =
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = \"0.2.1\"\n";
    let (_directory, manifest, config) = project(manifest_source, CONFIG)?;
    add_database(&config, &manifest, "local", Some("sqlite"), None, None)?;
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(&manifest)?)?;
    assert_eq!(
        manifest["dependencies"]["axvora"]["version"].as_str(),
        Some("0.2.1")
    );
    assert_eq!(
        manifest["dependencies"]["axvora"]["features"][0].as_str(),
        Some("sqlite-migrations")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn restores_the_config_when_the_manifest_cannot_be_written()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let original = fs::read_to_string(&config)?;
    let real = manifest.with_extension("real");
    fs::rename(&manifest, &real)?;
    std::os::unix::fs::symlink(&real, &manifest)?;
    let result = add_database(&config, &manifest, "local", None, None, None);
    assert!(result.is_err(), "writing through a symlink must fail");
    assert_eq!(fs::read_to_string(&config)?, original);
    Ok(())
}

#[test]
fn registers_the_database_provider_in_the_application_source()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let source = directory.path().join("src");
    fs::create_dir(&source)?;
    let lib = source.join("lib.rs");
    fs::write(&lib, LIB)?;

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
