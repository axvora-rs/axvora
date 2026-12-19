use super::*;

#[test]
fn parses_database_read_commands() {
    for args in [
        vec!["axvora", "db", "list"],
        vec!["axvora", "db", "inspect", "users"],
        vec!["axvora", "db", "schema", "users"],
        vec!["axvora", "db", "health"],
        vec!["axvora", "db", "migrate", "--service", "orders"],
        vec![
            "axvora",
            "db",
            "migration",
            "create",
            "add_orders",
            "--service",
            "orders",
        ],
        vec!["axvora", "db", "migration", "status", "--service", "orders"],
        vec!["axvora", "db", "migration", "plan", "--service", "orders"],
        vec![
            "axvora",
            "db",
            "migration",
            "rollback",
            "--service",
            "orders",
            "--to",
            "0",
        ],
        vec![
            "axvora",
            "db",
            "migration",
            "rollback",
            "--service",
            "orders",
            "--to",
            "1700000000000000000",
            "--confirm",
        ],
    ] {
        assert!(
            Cli::try_parse_from(args.clone()).is_ok(),
            "failed to parse {args:?}"
        );
    }
}

#[cfg(feature = "migrations")]
#[test]
fn rollback_plan_orders_down_migrations_and_rejects_forward_only_changes() {
    let statuses = vec![
        axvora_db::MigrationStatus {
            version: 10,
            description: "create users".into(),
            state: axvora_db::MigrationState::Applied,
            reversible: true,
        },
        axvora_db::MigrationStatus {
            version: 20,
            description: "add index".into(),
            state: axvora_db::MigrationState::Applied,
            reversible: true,
        },
        axvora_db::MigrationStatus {
            version: 30,
            description: "pending change".into(),
            state: axvora_db::MigrationState::Pending,
            reversible: true,
        },
    ];
    let rollback = plan_migration_rollback(&statuses, 10)
        .unwrap_or_else(|error| panic!("rollback plan should be valid: {error}"));
    assert_eq!(
        rollback
            .iter()
            .map(|migration| migration.version)
            .collect::<Vec<_>>(),
        vec![20]
    );
    assert!(plan_migration_rollback(&statuses, 11).is_err());

    let mut forward_only = statuses;
    forward_only[1].reversible = false;
    assert!(plan_migration_rollback(&forward_only, 0).is_err());
}

#[test]
fn database_inspection_never_displays_connection_credentials() {
    let config = DatabaseConfig::new(
        DatabaseId::new("users").unwrap_or_else(|error| panic!("valid test id: {error}")),
        "postgres://alice:secret@example.test/users",
    )
    .unwrap_or_else(|error| panic!("valid test config: {error}"));

    let output = database_inspection(&config).join("\n");
    assert!(output.contains("provider: postgres"));
    assert!(!output.contains("secret"));
    assert!(!output.contains("alice"));
    assert!(!output.contains("example.test"));
}

#[test]
fn database_connection_errors_are_actionable_and_redacted() {
    let config = DatabaseConfig::new(
        DatabaseId::new("users").unwrap_or_else(|error| panic!("valid test id: {error}")),
        "postgres://alice:secret@example.test/users",
    )
    .unwrap_or_else(|error| panic!("valid test config: {error}"));

    let error = database_connection_error(&config);

    assert!(error.contains("check its URL or environment reference"));
    assert!(error.contains("enabled CLI provider feature"));
    assert!(!error.contains("secret"));
    assert!(!error.contains("alice"));
    assert!(!error.contains("example.test"));
}

#[cfg(unix)]
#[test]
fn atomic_config_updates_preserve_restricted_permissions() {
    use super::super::file_ops::atomic_write;
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let path = directory.path().join("axvora.toml");
    fs::write(&path, "secret = 'reference only'\n").unwrap_or_else(|error| panic!("{error}"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .unwrap_or_else(|error| panic!("{error}"));

    atomic_write(&path, "secret = 'updated reference'\n")
        .unwrap_or_else(|error| panic!("atomic update should succeed: {error}"));

    assert_eq!(
        fs::metadata(path)
            .unwrap_or_else(|error| panic!("{error}"))
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

#[cfg(unix)]
#[test]
fn atomic_config_updates_refuse_symlink_targets() {
    use super::super::file_ops::atomic_write;
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let target = directory.path().join("outside.toml");
    let link = directory.path().join("axvora.toml");
    fs::write(&target, "original = true\n").unwrap_or_else(|error| panic!("{error}"));
    symlink(&target, &link).unwrap_or_else(|error| panic!("{error}"));

    assert!(atomic_write(&link, "overwritten = true\n").is_err());
    assert_eq!(
        fs::read_to_string(target).unwrap_or_default(),
        "original = true\n"
    );
    assert!(
        fs::symlink_metadata(link)
            .unwrap_or_else(|error| panic!("{error}"))
            .file_type()
            .is_symlink()
    );
}

#[test]
fn creates_reversible_migration_pairs_by_default_and_rejects_path_traversal() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let created = create_migration_files("add_orders", directory.path(), true)
        .unwrap_or_else(|error| panic!("migration pair should be created: {error}"));

    assert_eq!(created.len(), 2);
    assert!(created.iter().all(|path| path.is_file()));
    assert!(
        created[0]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .ends_with("_add_orders.up.sql")
    );
    assert!(
        created[1]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .ends_with("_add_orders.down.sql")
    );
    assert_eq!(
        created[0]
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| &name[..name.len() - ".up.sql".len()]),
        created[1]
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| &name[..name.len() - ".down.sql".len()])
    );
    let simple = create_migration_files("legacy_style", directory.path(), false)
        .unwrap_or_else(|error| panic!("simple migration should be created: {error}"));
    assert_eq!(simple.len(), 1);
    assert!(
        simple[0]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .ends_with("_legacy_style.sql")
    );
    assert!(create_migration_files("../orders", directory.path(), true).is_err());
}
