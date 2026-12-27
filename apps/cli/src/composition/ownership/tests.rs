use super::*;
use std::str::FromStr;

#[test]
fn equal_content_does_not_change_external_provenance() {
    let decision = assess_removal(
        "database.sqlite",
        &ResourceProvenance::PreExistingExternal,
        &ResourceSharing::Exclusive,
        ResourceDrift::InSync,
    );
    assert!(matches!(decision, RemovalDecision::Refuse { .. }));
}

#[test]
fn removal_preserves_resources_required_by_another_module() {
    let sharing = ResourceSharing::Shared {
        required_by: BTreeSet::from(["database.sqlite".to_owned(), "migration.runner".to_owned()]),
    };
    assert_eq!(
        assess_removal(
            "database.sqlite",
            &ResourceProvenance::ManagedBy {
                module_id: "database.sqlite".to_owned(),
            },
            &sharing,
            ResourceDrift::InSync,
        ),
        RemovalDecision::PreserveShared {
            required_by: BTreeSet::from(["migration.runner".to_owned()]),
        }
    );
}

#[test]
fn modified_managed_resources_are_not_removed() {
    assert!(matches!(
        assess_removal(
            "auth",
            &ResourceProvenance::ManagedBy {
                module_id: "auth".to_owned(),
            },
            &ResourceSharing::Exclusive,
            ResourceDrift::Modified,
        ),
        RemovalDecision::Refuse { .. }
    ));
}

#[test]
fn adopted_resources_can_be_removed_only_by_the_adopting_module() {
    let adopted = ResourceProvenance::AdoptedBy {
        module_id: "database.sqlite".to_owned(),
    };
    assert_eq!(
        assess_removal(
            "database.sqlite",
            &adopted,
            &ResourceSharing::Exclusive,
            ResourceDrift::InSync,
        ),
        RemovalDecision::Remove
    );
    assert!(matches!(
        assess_removal(
            "database.postgres",
            &adopted,
            &ResourceSharing::Exclusive,
            ResourceDrift::InSync,
        ),
        RemovalDecision::Refuse { .. }
    ));
}

#[test]
fn missing_conflicting_and_unknown_drift_are_never_removed() {
    let managed = ResourceProvenance::ManagedBy {
        module_id: "database.sqlite".to_owned(),
    };
    for drift in [
        ResourceDrift::Missing,
        ResourceDrift::Conflicting,
        ResourceDrift::Unknown,
    ] {
        assert!(matches!(
            assess_removal(
                "database.sqlite",
                &managed,
                &ResourceSharing::Exclusive,
                drift,
            ),
            RemovalDecision::Refuse { .. }
        ));
    }
}

#[test]
fn unknown_ownership_is_not_promoted_by_matching_content() {
    assert!(matches!(
        assess_removal(
            "database.sqlite",
            &ResourceProvenance::Unknown,
            &ResourceSharing::Exclusive,
            ResourceDrift::InSync,
        ),
        RemovalDecision::Refuse { .. }
    ));
}

#[test]
fn shared_resource_is_removable_after_its_last_module_releases_it() {
    assert_eq!(
        assess_removal(
            "database.sqlite",
            &ResourceProvenance::ManagedBy {
                module_id: "database.sqlite".to_owned(),
            },
            &ResourceSharing::Shared {
                required_by: BTreeSet::from(["database.sqlite".to_owned()]),
            },
            ResourceDrift::InSync,
        ),
        RemovalDecision::Remove
    );
}

#[test]
fn marker_metadata_is_ignored_but_developer_comments_are_drift() -> Result<(), String> {
    let mut document = toml_edit::DocumentMut::from_str(
        "[databases.local]\nurl = \"sqlite://local.db?mode=rwc\"\n",
    )
    .map_err(|error| error.to_string())?;
    let table = document["databases"]["local"]
        .as_table_mut()
        .ok_or("database table missing")?;
    mark_managed(table, "database.sqlite");
    assert_eq!(inspect_marker(table).1, ResourceDrift::InSync);
    record_owned_service_reference(table, "worker")?;
    assert_eq!(inspect_marker(table).1, ResourceDrift::InSync);

    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default()
        .to_owned();
    table
        .decor_mut()
        .set_prefix(format!("# developer note\n{prefix}"));
    assert_eq!(inspect_marker(table).1, ResourceDrift::Modified);
    Ok(())
}
