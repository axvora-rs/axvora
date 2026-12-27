use std::{fs, path::PathBuf};

use super::{
    AuthOptions, add_auth, add_database, add_database_with_adoption, add_observability,
    plan_database, remove_database, remove_database_provider, wire_database_provider,
};

fn project(
    manifest: &str,
    config: &str,
) -> Result<(tempfile::TempDir, PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let manifest_path = directory.path().join("Cargo.toml");
    let config_path = directory.path().join("axvora.toml");
    fs::write(&manifest_path, manifest)?;
    fs::write(&config_path, config)?;
    let source = directory.path().join("src");
    fs::create_dir(&source)?;
    fs::write(source.join("lib.rs"), LIB)?;
    Ok((directory, manifest_path, config_path))
}

fn auth_project(
    manifest: &str,
    config: &str,
    lib: &str,
) -> Result<(tempfile::TempDir, PathBuf, PathBuf, PathBuf), Box<dyn std::error::Error>> {
    let (directory, manifest_path, config_path) = project(manifest, config)?;
    let source = directory.path().join("src");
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
    let builder = resources::register(builder);
    Ok(builder.register_http(Handler).build()?)
}
"#;

fn options() -> AuthOptions {
    AuthOptions {
        jwt: false,
        oidc: false,
        session: false,
        csrf: false,
        remove: false,
        allow_public_routes: false,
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

mod auth;
mod database;
mod database_alias;
mod database_concurrency;
mod database_failures;
mod database_provider_removal;
mod database_validation;
mod database_wiring;
mod observability;
