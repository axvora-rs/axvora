use super::super::*;
use std::fs;

#[test]
fn recovery_rolls_back_interrupted_authentication_add_without_source_backups()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest_path = root.join("Cargo.toml");
    let config_path = root.join("axvora.toml");
    let source_path = root.join("src/lib.rs");
    let security_path = root.join("src/security.rs");
    fs::create_dir(root.join("src"))?;
    let manifest_before = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let config = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n\n[services.sales-api]\nenabled = true\n";
    let source_before = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\n\nmod resources;\n\nfn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n    let builder = resources::register(builder);\n    Ok(builder.register_http(Handler).build()?)\n}\n";
    fs::write(&manifest_path, manifest_before)?;
    fs::write(&config_path, config)?;
    fs::write(&source_path, source_before)?;
    crate::add::add_auth(
        &config_path,
        &manifest_path,
        &crate::add::AuthOptions {
            jwt: false,
            oidc: false,
            session: false,
            csrf: false,
            remove: false,
            allow_public_routes: false,
        },
    )?;
    let manifest_after = fs::read_to_string(&manifest_path)?;
    let source_after = fs::read_to_string(&source_path)?;
    let security_after = fs::read_to_string(&security_path)?;
    let action = RecoveryAction::Module(ModuleRecovery::AuthenticationAdd {
        owned_features: vec!["security".to_owned()],
    });
    let journal = begin(
        &root,
        &action,
        [
            (
                "Cargo.toml".to_owned(),
                manifest_path.clone(),
                Some(manifest_before.to_owned()),
                Some(manifest_after.clone()),
            ),
            (
                "src/lib.rs".to_owned(),
                source_path.clone(),
                Some(source_before.to_owned()),
                Some(source_after),
            ),
            (
                "src/security.rs".to_owned(),
                security_path.clone(),
                None,
                Some(security_after),
            ),
        ]
        .into_iter(),
    )?;
    // Simulate process death after the manifest and new module were written,
    // while the application composition root still has its baseline state.
    fs::write(&manifest_path, &manifest_after)?;
    fs::write(&source_path, source_before)?;

    let message = recover(&root)?;

    assert!(message.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(&manifest_path)?, manifest_before);
    assert_eq!(fs::read_to_string(&source_path)?, source_before);
    assert!(!security_path.exists());
    assert!(!journal.exists());
    Ok(())
}

#[test]
fn recovery_restores_interrupted_authentication_removal_without_source_backups()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest_path = root.join("Cargo.toml");
    let config_path = root.join("axvora.toml");
    let source_path = root.join("src/lib.rs");
    let security_path = root.join("src/security.rs");
    fs::create_dir(root.join("src"))?;
    let manifest_before = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let config = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n\n[services.sales-api]\nenabled = true\n";
    let source_before = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\n\nmod resources;\n\nfn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n    let builder = resources::register(builder);\n    Ok(builder.register_http(Handler).build()?)\n}\n";
    fs::write(&manifest_path, manifest_before)?;
    fs::write(&config_path, config)?;
    fs::write(&source_path, source_before)?;
    let add_options = crate::add::AuthOptions {
        jwt: false,
        oidc: false,
        session: false,
        csrf: false,
        remove: false,
        allow_public_routes: false,
    };
    crate::add::add_auth(&config_path, &manifest_path, &add_options)?;
    let mut shared_manifest = fs::read_to_string(&manifest_path)?;
    shared_manifest.push_str(
        "\n[package.metadata.axvora.add-observability]\nadded-features = []\nrequired-features = [\"security\"]\n",
    );
    fs::write(&manifest_path, shared_manifest)?;
    let manifest_before_remove = fs::read_to_string(&manifest_path)?;
    let source_before_remove = fs::read_to_string(&source_path)?;
    let security_before_remove = fs::read_to_string(&security_path)?;
    let remove_options = crate::add::AuthOptions {
        remove: true,
        allow_public_routes: true,
        ..add_options
    };
    crate::add::add_auth(&config_path, &manifest_path, &remove_options)?;
    let manifest_after_remove = fs::read_to_string(&manifest_path)?;
    let source_after_remove = fs::read_to_string(&source_path)?;
    assert!(!security_path.exists());

    let action = RecoveryAction::Module(ModuleRecovery::AuthenticationRemove {
        owned_features: Some(vec!["security".to_owned()]),
        required_features: Some(vec!["security".to_owned()]),
        ownership_order: Some(vec!["add-auth".to_owned(), "add-observability".to_owned()]),
    });
    let journal = begin(
        &root,
        &action,
        [
            (
                "Cargo.toml".to_owned(),
                manifest_path.clone(),
                Some(manifest_before_remove.clone()),
                Some(manifest_after_remove.clone()),
            ),
            (
                "src/lib.rs".to_owned(),
                source_path.clone(),
                Some(source_before_remove.clone()),
                Some(source_after_remove.clone()),
            ),
            (
                "src/security.rs".to_owned(),
                security_path.clone(),
                Some(security_before_remove.clone()),
                None,
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&manifest_path, &manifest_after_remove)?;
    fs::write(&source_path, &source_after_remove)?;

    let message = recover(&root)?;

    assert!(message.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(&manifest_path)?, manifest_before_remove);
    assert_eq!(fs::read_to_string(&source_path)?, source_before_remove);
    assert_eq!(fs::read_to_string(&security_path)?, security_before_remove);
    assert!(!journal.exists());
    Ok(())
}

#[test]
fn recovery_restores_an_interrupted_database_provider_uninstall()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let manifest_path = root.join("Cargo.toml");
    let config_path = root.join("axvora.toml");
    let source_path = root.join("src/lib.rs");
    fs::create_dir(root.join("src"))?;
    let manifest_before = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let config = "[application]\nname = \"sales-api\"\nenvironment = \"development\"\n\n[services.sales-api]\nenabled = true\n";
    let source_before = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\n\nmod resources;\n\nfn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n    let builder = resources::register(builder);\n    Ok(builder.register_http(Handler).build()?)\n}\n";
    fs::write(&manifest_path, manifest_before)?;
    fs::write(&config_path, config)?;
    fs::write(&source_path, source_before)?;
    crate::add::add_database(
        &config_path,
        &manifest_path,
        "local",
        Some("sqlite"),
        Some("sqlite://local.db?mode=rwc"),
        None,
    )
    .map_err(|error| format!("install provider recovery fixture: {error}"))?;
    crate::add::remove_database(&config_path, &manifest_path, "local")
        .map_err(|error| format!("remove provider recovery fixture instance: {error}"))?;
    let manifest_before_remove = fs::read_to_string(&manifest_path)?;
    let source_before_remove = fs::read_to_string(&source_path)?;
    crate::add::remove_database_provider(&config_path, &manifest_path, "sqlite")
        .map_err(|error| format!("remove provider recovery fixture integration: {error}"))?;
    let manifest_after_remove = fs::read_to_string(&manifest_path)?;
    let source_after_remove = fs::read_to_string(&source_path)?;

    let action = RecoveryAction::Module(ModuleRecovery::DatabaseProviderRemove {
        provider: "sqlite".to_owned(),
        facade_dependency: "axvora".to_owned(),
        ownership_baseline: CargoFeatureBaseline {
            dependency_was_string: false,
            features_field_existed: true,
        },
        registration_added: true,
        import_added: true,
        owned_features: vec!["sqlite-migrations".to_owned()],
        required_features: vec!["sqlite-migrations".to_owned()],
        ownership_order: Some(vec![
            "database-providers".to_owned(),
            "add-database-provider-sqlite".to_owned(),
        ]),
    });
    let restored_source = match &action {
        RecoveryAction::Module(ModuleRecovery::DatabaseProviderRemove {
            provider,
            facade_dependency,
            ownership_baseline,
            registration_added,
            import_added,
            owned_features,
            required_features,
            ownership_order,
        }) => crate::add::undo_database_provider_remove(
            "src/lib.rs",
            &source_after_remove,
            crate::add::ProviderRemovalUndo {
                provider,
                facade_dependency,
                ownership_baseline,
                registration_added: *registration_added,
                import_added: *import_added,
                owned_features,
                required_features,
                ownership_order: ownership_order.as_deref(),
            },
        )?,
        _ => return Err("test created the wrong recovery action".into()),
    };
    assert_eq!(restored_source, source_before_remove);
    let journal = begin(
        &root,
        &action,
        [
            (
                "Cargo.toml".to_owned(),
                manifest_path.clone(),
                Some(manifest_before_remove.clone()),
                Some(manifest_after_remove.clone()),
            ),
            (
                "src/lib.rs".to_owned(),
                source_path.clone(),
                Some(source_before_remove.clone()),
                Some(source_after_remove.clone()),
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&manifest_path, &manifest_after_remove)?;

    let message =
        recover(&root).map_err(|error| format!("recover provider removal fixture: {error}"))?;

    assert!(message.contains("safely rolled back"));
    assert_eq!(fs::read_to_string(&manifest_path)?, manifest_before_remove);
    assert_eq!(fs::read_to_string(&source_path)?, source_before_remove);
    assert!(!journal.exists());
    Ok(())
}

fn observability_fixture(
    root: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf, String, String), Box<dyn std::error::Error>> {
    fs::create_dir(root.join("src"))?;
    let manifest = root.join("Cargo.toml");
    let main = root.join("src/main.rs");
    let manifest_source = "[package]\nname = \"sales-api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = { version = \"0.2.2\", features = [\"api\"] }\n";
    let library_source = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\n\nmod resources;\n\nfn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n    let builder = resources::register(builder);\n    Ok(builder.register_http(Handler).build()?)\n}\n";
    let main_source = "#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n    app::run().await\n}\n";
    fs::write(&manifest, manifest_source)?;
    fs::write(root.join("src/lib.rs"), library_source)?;
    fs::write(&main, main_source)?;
    Ok((
        manifest,
        main,
        manifest_source.to_owned(),
        main_source.to_owned(),
    ))
}

#[test]
fn recovery_rolls_back_interrupted_observability_add() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let (manifest, main, manifest_before, main_before) = observability_fixture(&root)?;
    crate::add::add_observability(&manifest, false)?;
    let manifest_after = fs::read_to_string(&manifest)?;
    let main_after = fs::read_to_string(&main)?;
    let action = RecoveryAction::Module(ModuleRecovery::ObservabilityAdd {
        facade_dependency: "axvora".to_owned(),
        owned_features: vec!["observability-logging".to_owned()],
    });
    let journal = begin(
        &root,
        &action,
        [
            (
                "Cargo.toml".to_owned(),
                manifest.clone(),
                Some(manifest_before.clone()),
                Some(manifest_after.clone()),
            ),
            (
                "src/main.rs".to_owned(),
                main.clone(),
                Some(main_before.clone()),
                Some(main_after),
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&main, &main_before)?;

    recover(&root)?;

    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&main)?, main_before);
    assert!(!journal.exists());
    Ok(())
}

#[test]
fn recovery_restores_interrupted_observability_removal() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let (manifest, main, _, _) = observability_fixture(&root)?;
    crate::add::add_observability(&manifest, false)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let main_before = fs::read_to_string(&main)?;
    crate::add::add_observability(&manifest, true)?;
    let manifest_after = fs::read_to_string(&manifest)?;
    let main_after = fs::read_to_string(&main)?;
    let action = RecoveryAction::Module(ModuleRecovery::ObservabilityRemove {
        facade_dependency: "axvora".to_owned(),
        owned_features: Some(vec!["observability-logging".to_owned()]),
        required_features: Some(vec!["observability-logging".to_owned()]),
        ownership_order: Some(vec!["add-observability".to_owned()]),
    });
    let journal = begin(
        &root,
        &action,
        [
            (
                "Cargo.toml".to_owned(),
                manifest.clone(),
                Some(manifest_before.clone()),
                Some(manifest_after.clone()),
            ),
            (
                "src/main.rs".to_owned(),
                main.clone(),
                Some(main_before.clone()),
                Some(main_after.clone()),
            ),
        ]
        .into_iter(),
    )?;
    fs::write(&manifest, &manifest_after)?;
    fs::write(&main, &main_after)?;

    recover(&root)?;

    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);
    assert_eq!(fs::read_to_string(&main)?, main_before);
    assert!(!journal.exists());
    Ok(())
}
