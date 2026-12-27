use std::{fs, fs::OpenOptions, path::Path};

/// Process-wide exclusive lock for one application's composition operations.
pub(crate) struct ProjectLock {
    _file: fs::File,
}

impl ProjectLock {
    pub(crate) fn acquire(application_root: &Path) -> Result<Self, String> {
        let state_directory = application_root.join(".axvora");
        match fs::symlink_metadata(&state_directory) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "refusing unsafe composition state directory: {}",
                    state_directory.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                #[cfg(unix)]
                let create = {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&state_directory)
                };
                #[cfg(not(unix))]
                let create = fs::create_dir(&state_directory);
                match create {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        let metadata = fs::symlink_metadata(&state_directory)
                            .map_err(|error| format!("{}: {error}", state_directory.display()))?;
                        if metadata.file_type().is_symlink() || !metadata.is_dir() {
                            return Err(format!(
                                "refusing unsafe composition state directory: {}",
                                state_directory.display()
                            ));
                        }
                    }
                    Err(error) => {
                        return Err(format!("{}: {error}", state_directory.display()));
                    }
                }
            }
            Err(error) => return Err(format!("{}: {error}", state_directory.display())),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let metadata = fs::symlink_metadata(&state_directory)
                .map_err(|error| format!("{}: {error}", state_directory.display()))?;
            if metadata.permissions().mode() & 0o022 != 0
                || metadata.uid() != nix::unistd::geteuid().as_raw()
            {
                return Err(format!(
                    "composition state directory must be owned by this user and not group/world writable: {}",
                    state_directory.display()
                ));
            }
        }
        let lock_path = state_directory.join("composition.lock");
        if let Ok(metadata) = fs::symlink_metadata(&lock_path)
            && (metadata.file_type().is_symlink() || !metadata.is_file())
        {
            return Err(format!(
                "refusing unsafe composition lock path: {}",
                lock_path.display()
            ));
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
        }
        let file = options
            .open(&lock_path)
            .map_err(|error| format!("{}: {error}", lock_path.display()))?;
        file.try_lock().map_err(|error| {
            format!(
                "another composition operation holds the project lock `{}`: {error}",
                lock_path.display()
            )
        })?;
        Ok(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn excludes_concurrent_composition_and_releases_on_drop()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let first = ProjectLock::acquire(directory.path())
            .map_err(|error| format!("first project lock acquisition failed: {error}"))?;
        let second_error = ProjectLock::acquire(directory.path()).err();
        assert!(
            second_error
                .as_deref()
                .is_some_and(|error| error.contains("another composition operation holds")),
            "a second lock attempt must fail specifically because the first lock is held: {second_error:?}"
        );
        drop(first);
        assert_child_lock_result(directory.path(), "unlocked")?;
        Ok(())
    }

    #[test]
    fn project_lock_excludes_and_releases_across_processes()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let lock = ProjectLock::acquire(directory.path())?;
        assert_child_lock_result(directory.path(), "locked")?;
        drop(lock);
        assert_child_lock_result(directory.path(), "unlocked")?;
        Ok(())
    }

    fn assert_child_lock_result(
        path: &Path,
        expected: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let executable = std::env::current_exe()?;
        let output = Command::new(executable)
            .env_clear()
            .env("AXVORA_LOCK_TEST_PATH", path)
            .env("AXVORA_LOCK_TEST_EXPECTED", expected)
            .args([
                "--exact",
                "composition::transaction::tests::subprocess_observes_project_lock",
            ])
            .output()?;
        assert!(
            output.status.success(),
            "lock subprocess failed with {}\nstdout: {}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    #[test]
    fn subprocess_observes_project_lock() -> Result<(), Box<dyn std::error::Error>> {
        let (Some(path), Some(expected)) = (
            std::env::var_os("AXVORA_LOCK_TEST_PATH"),
            std::env::var("AXVORA_LOCK_TEST_EXPECTED").ok(),
        ) else {
            return Ok(());
        };
        let acquired = ProjectLock::acquire(Path::new(&path)).is_ok();
        assert_eq!(acquired, expected == "unlocked");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_state_directory_and_lock_file() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir()?;
        let redirected = tempfile::tempdir()?;
        symlink(redirected.path(), directory.path().join(".axvora"))?;
        assert!(ProjectLock::acquire(directory.path()).is_err());

        let second = tempfile::tempdir()?;
        fs::create_dir(second.path().join(".axvora"))?;
        let target = second.path().join("outside.lock");
        fs::write(&target, "keep this file")?;
        symlink(&target, second.path().join(".axvora/composition.lock"))?;
        assert!(ProjectLock::acquire(second.path()).is_err());
        assert_eq!(fs::read_to_string(target)?, "keep this file");
        Ok(())
    }
}
