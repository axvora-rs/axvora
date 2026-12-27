use std::fs;

use super::*;
use crate::composition::test_support::{committed_repo, git};

#[test]
fn snapshot_detects_branch_switch_without_project_file_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let repository = committed_repo()?;
    let before = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    git(repository.path(), &["branch", "feature"])?;
    git(repository.path(), &["checkout", "--quiet", "feature"])?;
    let after = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    assert_ne!(before, after);
    assert_eq!(
        fs::read_to_string(repository.path().join("tracked.txt"))?,
        "stable"
    );
    Ok(())
}

#[test]
fn snapshot_detects_head_movement_on_the_same_branch() -> Result<(), Box<dyn std::error::Error>> {
    let repository = committed_repo()?;
    let before = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    git(
        repository.path(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "advance",
        ],
    )?;
    let after = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    assert_ne!(before, after);
    assert_eq!(before.head, after.head);
    assert_ne!(before.revision, after.revision);
    Ok(())
}

#[test]
fn snapshot_resolves_packed_branch_references() -> Result<(), Box<dyn std::error::Error>> {
    let repository = committed_repo()?;
    let before = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    git(repository.path(), &["pack-refs", "--all", "--prune"])?;
    let after = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    assert_eq!(before, after);
    Ok(())
}

#[test]
fn snapshot_resolves_a_linked_worktree_git_directory() -> Result<(), Box<dyn std::error::Error>> {
    let repository = committed_repo()?;
    let worktrees = tempfile::tempdir()?;
    let linked = worktrees.path().join("linked");
    git(
        repository.path(),
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            linked.to_str().ok_or("worktree path is not UTF-8")?,
        ],
    )?;
    let primary = GitSnapshot::capture(repository.path())?.ok_or("Git snapshot missing")?;
    let linked_snapshot =
        GitSnapshot::capture(&linked)?.ok_or("linked worktree snapshot missing")?;
    assert_ne!(primary.repository_root, linked_snapshot.repository_root);
    assert_eq!(primary.revision, linked_snapshot.revision);
    assert_ne!(primary.head, linked_snapshot.head);
    Ok(())
}

#[test]
fn projects_without_git_metadata_have_no_snapshot() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    assert!(GitSnapshot::capture(directory.path())?.is_none());
    Ok(())
}
