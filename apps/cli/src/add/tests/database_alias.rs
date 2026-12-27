use super::*;

#[test]
fn supports_an_aliased_facade_dependency() -> Result<(), Box<dyn std::error::Error>> {
    let alias_manifest = MANIFEST.replace(
        "axvora = { path = \"/tmp/axvora\", features = [\"api\"] }",
        "framework = { package = \"axvora\", path = \"/tmp/axvora\", features = [\"api\"] }",
    );
    let alias_lib = LIB.replace("use axvora::{", "use framework::{");
    let (directory, manifest, config) = project(&alias_manifest, CONFIG)?;
    let source = directory.path().join("src/lib.rs");
    fs::write(&source, alias_lib)?;

    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;

    let manifest: toml::Value = toml::from_str(&fs::read_to_string(manifest)?)?;
    let features = manifest["dependencies"]["framework"]["features"]
        .as_array()
        .ok_or("aliased features array")?;
    assert!(
        features
            .iter()
            .any(|feature| feature.as_str() == Some("sqlite-migrations"))
    );
    let source = fs::read_to_string(source)?;
    assert!(source.contains("use framework::{database,"));
    assert!(source.contains("database::sqlite::SqliteProvider"));
    Ok(())
}

#[test]
fn supports_a_workspace_inherited_facade_alias_without_editing_workspace_manifest()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let workspace_manifest = directory.path().join("Cargo.toml");
    let workspace = "[workspace]\nmembers = [\"application\"]\nresolver = \"3\"\n\n[workspace.dependencies]\nframework = { package = \"axvora\", path = \"/tmp/axvora\", features = [\"api\"] }\n";
    fs::write(&workspace_manifest, workspace)?;
    let app = directory.path().join("application");
    fs::create_dir_all(app.join("src"))?;
    let manifest = app.join("Cargo.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nframework = { workspace = true }\n",
    )?;
    fs::write(
        app.join("src/lib.rs"),
        LIB.replace("use axvora::{", "use framework::{"),
    )?;
    let config = app.join("axvora.toml");
    fs::write(&config, CONFIG)?;

    add_database(
        &config,
        &manifest,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )?;

    let member: toml::Value = toml::from_str(&fs::read_to_string(&manifest)?)?;
    assert!(member["dependencies"]["framework"]["workspace"].as_bool() == Some(true));
    assert!(
        member["dependencies"]["framework"]["features"]
            .as_array()
            .is_some_and(|features| features
                .iter()
                .any(|feature| feature.as_str() == Some("sqlite-migrations")))
    );
    assert_eq!(fs::read_to_string(workspace_manifest)?, workspace);
    assert!(fs::read_to_string(app.join("src/lib.rs"))?.contains("use framework::{database,"));
    Ok(())
}
