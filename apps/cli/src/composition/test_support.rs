use std::{fs, path::Path, process::Command};

pub(crate) fn git(root: &Path, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "AXVORA test")
        .env("GIT_AUTHOR_EMAIL", "axvora-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "AXVORA test")
        .env("GIT_COMMITTER_EMAIL", "axvora-test@example.invalid")
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

pub(crate) fn committed_repo() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let repository = tempfile::tempdir()?;
    git(repository.path(), &["init", "--quiet", "-b", "main"])?;
    fs::write(repository.path().join("tracked.txt"), "stable")?;
    git(repository.path(), &["add", "tracked.txt"])?;
    git(repository.path(), &["commit", "--quiet", "-m", "initial"])?;
    Ok(repository)
}
