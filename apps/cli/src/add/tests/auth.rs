use super::*;

#[test]
fn adds_auth_features_module_and_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let message = add_auth(&config, &manifest, &options())?;
    assert!(message.contains("deny by default"));

    let features = features(&manifest)?;
    for expected in ["api", "security"] {
        assert!(
            features.iter().any(|feature| feature == expected),
            "{expected}"
        );
    }
    assert!(!features.iter().any(|feature| feature == "session"));
    assert!(!features.iter().any(|feature| feature == "csrf"));
    let source = fs::read_to_string(&lib)?;
    assert!(source.contains("mod security; // axvora:auth"));
    assert!(source.contains("builder.security(security::layer()?)"));
    assert!(
        source.find("builder.security(security::layer()?)")
            < source.find("resources::register(builder)")
    );
    assert!(source.find("builder.security(security::layer()?)") < source.find(".register_http("));
    let module = fs::read_to_string(lib.parent().unwrap_or(&lib).join("security.rs"))?;
    assert!(module.contains("Outcome::deny(\"no explicit application route policy matched\")"));
    assert!(module.contains("AXVORA_AUTH_ALLOWED_ROUTES"));
    assert!(module.contains("allowed_routes.contains(&route)"));
    assert!(module.contains("AXVORA_API_KEY"));
    Ok(())
}

#[test]
fn repeated_auth_installation_is_a_verified_no_op() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, _lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let lib = manifest.parent().ok_or("project root")?.join("src/lib.rs");
    let lib_before = fs::read_to_string(&lib)?;
    let security = manifest
        .parent()
        .ok_or("project root")?
        .join("src/security.rs");
    let security_before = fs::read_to_string(&security)?;

    let message = add_auth(&config, &manifest, &options())?;

    assert!(message.contains("already configured and verified"));
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&lib)?, lib_before);
    assert_eq!(fs::read_to_string(&security)?, security_before);
    Ok(())
}

#[test]
fn repeated_auth_installation_refuses_drifted_security_source()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    let security = lib.parent().ok_or("source directory")?.join("security.rs");
    let modified = format!("{}\n// developer change\n", fs::read_to_string(&security)?);
    fs::write(&security, &modified)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let lib_before = fs::read_to_string(&lib)?;

    assert!(add_auth(&config, &manifest, &options()).is_err());

    assert_eq!(fs::read_to_string(&security)?, modified);
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&lib)?, lib_before);
    Ok(())
}

#[test]
fn refuses_to_overwrite_a_preexisting_security_file() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let security = lib.parent().ok_or("source directory")?.join("security.rs");
    let developer_source = "// application-owned security module\n";
    fs::write(&security, developer_source)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let library_before = fs::read_to_string(&lib)?;

    let error = match add_auth(&config, &manifest, &options()) {
        Ok(_) => return Err("pre-existing security source was overwritten".into()),
        Err(error) => error,
    };

    assert!(error.contains("developer-owned file"));
    assert_eq!(fs::read_to_string(&security)?, developer_source);
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(lib)?, library_before);
    Ok(())
}

#[test]
fn removal_reverts_managed_features_and_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    let mut remove = options();
    remove.remove = true;
    let error = match add_auth(&config, &manifest, &remove) {
        Ok(_) => return Err("auth removal unexpectedly made routes public".into()),
        Err(error) => error,
    };
    assert!(error.contains("can make every route public"));
    assert!(
        lib.parent()
            .ok_or("source directory")?
            .join("security.rs")
            .exists()
    );
    remove.allow_public_routes = true;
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
fn auth_removal_preserves_features_that_preceded_auth() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_source =
        MANIFEST.replace("features = [\"api\"]", "features = [\"api\", \"security\"]");
    let (_directory, manifest, config, lib) = auth_project(&manifest_source, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;

    let mut remove = options();
    remove.remove = true;
    remove.allow_public_routes = true;
    add_auth(&config, &manifest, &remove)?;

    assert_eq!(features(&manifest)?, vec!["api", "security"]);
    assert!(!fs::read_to_string(lib)?.contains("axvora:auth"));
    Ok(())
}

#[test]
fn unsupported_auth_capabilities_fail_without_changing_the_project()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let lib_before = fs::read_to_string(&lib)?;
    let mut add = options();
    add.oidc = true;

    assert!(add_auth(&config, &manifest, &add).is_err());
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&lib)?, lib_before);
    assert!(
        !lib.parent()
            .ok_or("source directory")?
            .join("security.rs")
            .exists()
    );
    Ok(())
}

#[test]
fn malformed_environment_configuration_fails_before_auth_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) =
        auth_project(MANIFEST, "[application\nname = \"${APP}\"\n", LIB)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let lib_before = fs::read_to_string(&lib)?;

    assert!(add_auth(&config, &manifest, &options()).is_err());
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&lib)?, lib_before);
    Ok(())
}

#[test]
fn auth_removal_refuses_to_delete_modified_security_source()
-> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    add_auth(&config, &manifest, &options())?;
    let security = lib.parent().ok_or("source directory")?.join("security.rs");
    let modified_security = format!("{}\n// developer change\n", fs::read_to_string(&security)?);
    fs::write(&security, &modified_security)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let lib_before = fs::read_to_string(&lib)?;

    let mut remove = options();
    remove.remove = true;
    remove.allow_public_routes = true;
    assert!(add_auth(&config, &manifest, &remove).is_err());

    assert_eq!(fs::read_to_string(&security)?, modified_security);
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&lib)?, lib_before);
    Ok(())
}

#[test]
fn removal_requires_existing_wiring() -> Result<(), Box<dyn std::error::Error>> {
    let (_directory, manifest, config, _lib) = auth_project(MANIFEST, CONFIG, LIB)?;
    let mut remove = options();
    remove.remove = true;
    remove.allow_public_routes = true;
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

#[test]
fn refuses_auth_when_security_would_be_registered_after_http_services()
-> Result<(), Box<dyn std::error::Error>> {
    let lib = r#"use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};

mod resources;

fn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {
    let builder = resources::register(AxvoraBuilder::new());
    let builder = builder.configuration(config)?;
    Ok(builder.register_http(Handler).build()?)
}
"#;
    let (_directory, manifest, config, lib_path) = auth_project(MANIFEST, CONFIG, lib)?;
    let manifest_before = fs::read_to_string(&manifest)?;

    assert!(add_auth(&config, &manifest, &options()).is_err());
    assert_eq!(fs::read_to_string(&lib_path)?, lib);
    assert_eq!(fs::read_to_string(manifest)?, manifest_before);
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
