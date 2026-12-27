use std::{fs, fs::OpenOptions, io::Write, path::Path};

mod atomic;
pub(super) use atomic::{
    atomic_write, atomic_write_if_unchanged, atomic_write_private, remove_file_if_unchanged,
};
#[cfg(test)]
pub(super) use atomic::{write_atomic_with, write_atomic_with_partial_write_failure};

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
        fs::remove_dir_all(path)
    }
    #[cfg(windows)]
    {
        let _ = (path, created, current);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "safe output directory identity checks are unavailable on Windows at the supported MSRV",
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, created, current);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "safe identity checks for output cleanup are unavailable on this platform",
        ))
    }
}

#[cfg(test)]
#[path = "file_ops_tests.rs"]
mod tests;
