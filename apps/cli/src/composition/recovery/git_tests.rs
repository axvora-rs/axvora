use std::fs;

use super::super::*;
use crate::composition::test_support::git;

#[test]
fn recovery_refuses_a_git_branch_change_and_preserves_journal_and_resources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let resource = root.join("managed.txt");
    fs::write(&resource, "before")?;
    git(&root, &["init", "--quiet", "-b", "main"])?;
    git(&root, &["add", "managed.txt"])?;
    git(&root, &["commit", "--quiet", "-m", "initial"])?;
    fs::create_dir(root.join(".axvora"))?;

    let journal = begin(
        &root,
        &RecoveryAction::Module(ModuleRecovery::AuthenticationAdd {
            owned_features: Vec::new(),
        }),
        [(
            "managed.txt".to_owned(),
            resource.clone(),
            Some("before".to_owned()),
            Some("after".to_owned()),
        )]
        .into_iter(),
    )?;
    let journal_text = fs::read_to_string(&journal)?;
    assert!(
        !journal_text.contains(root.to_string_lossy().as_ref()),
        "journal must not persist the absolute repository path"
    );
    let key = root.join(".axvora/composition-journal.key");
    assert!(key.is_file(), "journal key missing before branch switch");
    fs::write(&resource, "after")?;
    git(&root, &["branch", "feature"])?;
    git(&root, &["checkout", "--quiet", "feature"])?;
    assert!(key.is_file(), "Git branch switch removed journal key");

    let error = match recover(&root) {
        Ok(_) => return Err("recovery unexpectedly accepted the changed branch".into()),
        Err(error) => error,
    };
    assert!(error.contains("branch or HEAD changed"), "{error}");
    assert_eq!(fs::read_to_string(&resource)?, "after");
    assert!(journal.is_file(), "conflicting journal must be retained");
    Ok(())
}
