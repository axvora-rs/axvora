use std::fs;

use super::super::*;
use crate::composition::scope::CargoPackageScope;
use crate::composition::test_support::{committed_repo, git};
use crate::composition::{ApplicationScope, CompositionScope, GitSnapshot, ManagedResourceScope};

#[test]
fn apply_rejects_a_branch_switch_after_plan_without_file_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let repository = committed_repo()?;
    let root = repository.path().canonicalize()?;
    let manifest = root.join("Cargo.toml");
    fs::write(&manifest, "package-before")?;
    git(&root, &["add", "Cargo.toml"])?;
    git(&root, &["commit", "--quiet", "-m", "initial"])?;
    let git_snapshot = GitSnapshot::capture(&root)?.ok_or("Git snapshot missing")?;
    let plan = CompositionPlan {
        module_id: "database.sqlite".to_owned(),
        scope: CompositionScope::Application(ApplicationScope {
            root: root.clone(),
            package: CargoPackageScope {
                manifest: manifest.clone(),
                name: "app".to_owned(),
            },
        }),
        package_manifest: Some(manifest.clone()),
        git_snapshot: Some(git_snapshot),
        recovery: None,
        creates: Vec::new(),
        deletes: Vec::new(),
        changes: vec![PlannedFileChange::new(
            ManagedResourceScope {
                application: ApplicationScope {
                    root: root.clone(),
                    package: CargoPackageScope {
                        manifest: manifest.clone(),
                        name: "app".to_owned(),
                    },
                },
                resource_id: "Cargo.toml".to_owned(),
            },
            manifest.clone(),
            "package-before".to_owned(),
            "package-after".to_owned(),
        )],
    };

    git(&root, &["branch", "feature"])?;
    git(&root, &["checkout", "--quiet", "feature"])?;
    let error = match plan.apply() {
        Ok(()) => return Err("stale Git branch was unexpectedly accepted".into()),
        Err(error) => error,
    };
    assert!(error.contains("Git branch or HEAD changed"), "{error}");
    assert_eq!(fs::read_to_string(manifest)?, "package-before");
    Ok(())
}
