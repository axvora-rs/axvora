use super::*;

#[test]
fn add_database_fails_when_application_source_is_missing_without_mutating_project()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    fs::remove_file(directory.path().join("src/lib.rs"))?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let config_before = fs::read_to_string(&config)?;

    assert!(add_database(&config, &manifest, "local", Some("sqlite"), None, None).is_err());
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&config)?, config_before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn add_database_reports_non_file_source_read_errors_without_mutating_project()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let lib = directory.path().join("src/lib.rs");
    fs::remove_file(&lib)?;
    fs::create_dir(&lib)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let config_before = fs::read_to_string(&config)?;

    assert!(add_database(&config, &manifest, "local", Some("sqlite"), None, None).is_err());
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&config)?, config_before);
    Ok(())
}

#[test]
fn add_database_rejects_embedded_url_credentials_and_preserves_project()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config) = project(MANIFEST, CONFIG)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let config_before = fs::read_to_string(&config)?;
    for (name, url) in [
        ("primary", "postgres://operator:do-not-store@db.example/app"),
        (
            "analytics",
            "postgres://db.example/app?password=do-not-store",
        ),
    ] {
        let error = add_database(&config, &manifest, name, Some("postgres"), Some(url), None)
            .err()
            .ok_or("credential-bearing URL should be rejected")?;
        assert!(error.contains("${DATABASE_URL}"), "{error}");
        assert!(!error.contains("do-not-store"), "{error}");
    }
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&config)?, config_before);
    Ok(())
}
