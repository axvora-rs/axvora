use super::*;

#[test]
fn service_remove_requires_confirmation_and_archives_files_without_data_loss() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    let cargo = "[workspace]\nresolver = '2'\nmembers = ['services/accounts']\n";
    let config = "# preserve comment\n[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[databases.accounts]\nurl = 'sqlite::memory:'\n";
    fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("axvora.toml"), config).unwrap_or_else(|error| panic!("{error}"));
    let service_dir = root.join("services/accounts");
    fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        service_dir.join("service.toml"),
        "id = 'accounts'\nversion = '1.0.0'\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    fs::write(service_dir.join("customer-data.txt"), "retain records")
        .unwrap_or_else(|error| panic!("{error}"));
    let descriptors = [ServiceDescriptor::new(
        ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
        "1.0.0",
    )];

    let plan = remove_service(root, "accounts", false, &descriptors)
        .unwrap_or_else(|error| panic!("plan should succeed: {error}"));
    assert!(plan.contains("--confirm"));
    assert_eq!(
        fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
        cargo
    );
    assert_eq!(
        fs::read_to_string(root.join("axvora.toml")).unwrap_or_default(),
        config
    );
    assert!(service_dir.is_dir());

    remove_service(root, "accounts", true, &descriptors)
        .unwrap_or_else(|error| panic!("confirmed removal should succeed: {error}"));
    assert!(!service_dir.exists());
    let archive = root.join(".axvora-removed-services/accounts");
    assert_eq!(
        fs::read_to_string(archive.join("customer-data.txt")).unwrap_or_default(),
        "retain records"
    );
    let cargo: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default())
            .unwrap_or_else(|error| panic!("valid Cargo manifest: {error}"));
    assert!(
        cargo["workspace"]["members"]
            .as_array()
            .is_some_and(|members| members.is_empty())
    );
    let config_source = fs::read_to_string(root.join("axvora.toml")).unwrap_or_default();
    let config: toml::Value = toml::from_str(&config_source)
        .unwrap_or_else(|error| panic!("valid application config: {error}"));
    assert!(config_source.contains("# preserve comment"));
    assert!(
        config
            .as_table()
            .and_then(|root| root.get("services"))
            .and_then(toml::Value::as_table)
            .is_none_or(toml::Table::is_empty)
    );
    assert_eq!(
        config["databases"]["accounts"]["url"].as_str(),
        Some("sqlite::memory:")
    );
}

#[test]
fn service_remove_rejects_enabled_dependents_before_mutating_files() {
    use axvora_core::ServiceDependency;

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = '2'\nmembers = ['services/accounts', 'services/orders']\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let config = "[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[services.orders]\nenabled = true\n";
    fs::write(root.join("axvora.toml"), config).unwrap_or_else(|error| panic!("{error}"));
    for service in ["accounts", "orders"] {
        let service_dir = root.join("services").join(service);
        fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
        fs::write(
            service_dir.join("service.toml"),
            format!("id = '{service}'\nversion = '1.0.0'\n"),
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }
    let accounts = ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}"));
    let mut orders = ServiceDescriptor::new(
        ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
        "1.0.0",
    );
    orders
        .dependencies
        .push(ServiceDependency::required(accounts));
    let descriptors = [
        ServiceDescriptor::new(
            ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        ),
        orders,
    ];

    let result = remove_service(root, "accounts", true, &descriptors);
    assert!(result.is_err());
    assert!(root.join("services/accounts").is_dir());
    assert!(!root.join(".axvora-removed-services/accounts").exists());
    assert_eq!(
        fs::read_to_string(root.join("axvora.toml")).unwrap_or_default(),
        config
    );
}

#[test]
fn disabling_a_required_service_preserves_config_and_service_files() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    let config_path = root.join("axvora.toml");
    let original = "# keep this comment\n[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n\n[services.orders]\nenabled = false\n";
    fs::write(&config_path, original).unwrap_or_else(|error| panic!("{error}"));
    let service_dir = root.join("services/accounts");
    fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
    fs::write(service_dir.join("data.txt"), "preserve me")
        .unwrap_or_else(|error| panic!("{error}"));
    let descriptors = [
        ServiceDescriptor::new(
            ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        ),
        ServiceDescriptor::new(
            ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        ),
    ];

    set_service_enabled(&config_path, "accounts", false, &descriptors)
        .unwrap_or_else(|error| panic!("disable should succeed: {error}"));

    let updated = fs::read_to_string(&config_path).unwrap_or_default();
    let config: toml::Value =
        toml::from_str(&updated).unwrap_or_else(|error| panic!("valid config: {error}"));
    assert!(updated.contains("# keep this comment"));
    assert_eq!(
        config["services"]["accounts"]["enabled"].as_bool(),
        Some(false)
    );
    assert_eq!(
        config["services"]["orders"]["enabled"].as_bool(),
        Some(false)
    );
    assert_eq!(
        fs::read_to_string(service_dir.join("data.txt")).unwrap_or_default(),
        "preserve me"
    );

    set_service_enabled(&config_path, "accounts", true, &descriptors)
        .unwrap_or_else(|error| panic!("enable should succeed: {error}"));
    let config: toml::Value = toml::from_str(&fs::read_to_string(&config_path).unwrap_or_default())
        .unwrap_or_else(|error| panic!("valid config: {error}"));
    assert_eq!(
        config["services"]["accounts"]["enabled"].as_bool(),
        Some(true)
    );
    assert_eq!(
        fs::read_to_string(service_dir.join("data.txt")).unwrap_or_default(),
        "preserve me"
    );
}

#[test]
fn disabling_a_required_dependency_of_an_enabled_service_is_rejected() {
    use axvora_core::ServiceDependency;

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let config_path = directory.path().join("axvora.toml");
    let original = "[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[services.orders]\nenabled = true\n";
    fs::write(&config_path, original).unwrap_or_else(|error| panic!("{error}"));
    let accounts = ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}"));
    let mut orders = ServiceDescriptor::new(
        ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
        "1.0.0",
    );
    orders
        .dependencies
        .push(ServiceDependency::required(accounts));
    let descriptors = [
        ServiceDescriptor::new(
            ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        ),
        orders,
    ];

    let Err(error) = set_service_enabled(&config_path, "accounts", false, &descriptors) else {
        panic!("required dependency must remain enabled");
    };
    assert!(error.contains("requires service"));
    assert_eq!(
        fs::read_to_string(&config_path).unwrap_or_default(),
        original
    );
}

#[test]
fn service_scaffold_does_not_duplicate_a_workspace_glob() {
    let manifest = "[workspace]\nmembers = [\"services/*\"]\n";
    let updated = add_workspace_member(manifest, "services/accounts")
        .unwrap_or_else(|error| panic!("workspace glob should be accepted: {error}"));
    let workspace: toml::Value =
        toml::from_str(&updated).unwrap_or_else(|error| panic!("valid workspace TOML: {error}"));
    assert_eq!(
        workspace["workspace"]["members"]
            .as_array()
            .map(|array| array.len()),
        Some(1)
    );
}
