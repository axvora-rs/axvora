use std::{
    fs,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn ensure_regular_file(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("refusing unsafe file path: {}", path.display()));
    }
    Ok(())
}

pub(super) fn write_new_file(path: &Path, content: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all());
    if let Err(error) = result {
        drop(file);
        return match fs::remove_file(path) {
            Ok(()) => Err(format!("{}: {error}", path.display())),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("{}: {error}", path.display()))
            }
            Err(cleanup_error) => Err(format!(
                "{}: {error}; failed to remove partial file: {cleanup_error}",
                path.display()
            )),
        };
    }
    Ok(())
}

/// Creates a new output directory with owner-only Unix permissions. Writable
/// ancestors are allowed only when owned by the effective user or root. Shared writable
/// ancestors must be root-owned sticky directories.
/// Other platforms inherit the parent directory's ACLs.
pub(super) fn create_output_directory(path: &Path) -> Result<fs::Metadata, String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent_metadata =
        fs::metadata(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    if !parent_metadata.is_dir() {
        return Err(format!(
            "destination parent is not a directory: {}",
            parent.display()
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

        let effective_uid = nix::unistd::geteuid().as_raw();
        for ancestor in parent.ancestors() {
            let metadata = fs::metadata(ancestor)
                .map_err(|error| format!("{}: {error}", ancestor.display()))?;
            let mode = metadata.permissions().mode();
            let is_root_sticky = mode & 0o1000 != 0 && metadata.uid() == 0;
            let writable_by_untrusted_owner =
                mode & 0o200 != 0 && metadata.uid() != 0 && metadata.uid() != effective_uid;
            let writable_by_group_or_others = mode & 0o022 != 0;
            if (writable_by_group_or_others || writable_by_untrusted_owner) && !is_root_sticky {
                return Err(format!(
                    "refusing destination under a group-, world-, or foreign-owner-writable ancestor: {}",
                    ancestor.display()
                ));
            }
        }

        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
            .create(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn remove_created_directory(path: &Path, created: &fs::Metadata) -> std::io::Result<()> {
    let current = fs::symlink_metadata(path)?;
    if current.file_type().is_symlink() || !current.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "output path no longer names the created directory",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if current.dev() != created.dev() || current.ino() != created.ino() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "output directory was replaced before cleanup",
            ));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        match (
            created.volume_serial_number(),
            created.file_index(),
            current.volume_serial_number(),
            current.file_index(),
        ) {
            (
                Some(created_volume),
                Some(created_index),
                Some(current_volume),
                Some(current_index),
            ) if created_volume == current_volume && created_index == current_index => {}
            (Some(_), Some(_), Some(_), Some(_)) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "output directory was replaced before cleanup",
                ));
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "filesystem did not provide an output directory identity",
                ));
            }
        }
    }
    #[cfg(not(unix))]
    {
        #[cfg(not(windows))]
        {
            let _ = created;
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "safe identity checks for output cleanup are unavailable on this platform",
            ));
        }
    }
    fs::remove_dir_all(path)
}

pub(super) fn atomic_write(path: &Path, contents: &str) -> Result<(), std::io::Error> {
    write_atomic(path, contents, false)
}

pub(super) fn atomic_write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    write_atomic(path, contents, true)
}

fn write_atomic(path: &Path, contents: &str, private: bool) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path);
    let existing_permissions = match metadata {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to write through symlink",
            ));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to write non-regular file",
            ));
        }
        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (temp, mut file) = loop {
        let temp = temp_path(path);
        match options.write(true).create_new(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let write_result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = write_result.and_then(|()| {
        if let Some(permissions) = existing_permissions.filter(|_| !private) {
            fs::set_permissions(&temp, permissions)?;
        }
        fs::rename(&temp, path)
    });
    if let Err(error) = result {
        return match fs::remove_file(&temp) {
            Ok(()) => Err(error),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(error)
            }
            Err(cleanup_error) => Err(std::io::Error::other(format!(
                "{error}; failed to remove temporary file {}: {cleanup_error}",
                temp.display()
            ))),
        };
    }
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let name = format!(".{file_name}.{}.{sequence}.tmp", std::process::id());
    path.with_file_name(name)
}
