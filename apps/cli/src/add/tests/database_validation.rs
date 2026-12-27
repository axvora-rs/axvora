use super::*;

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
