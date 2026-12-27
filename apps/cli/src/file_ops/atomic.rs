use std::{
    fs,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn atomic_write(path: &Path, contents: &str) -> Result<(), std::io::Error> {
    write_atomic(path, contents, false, None)
}

pub(crate) fn atomic_write_private(path: &Path, contents: &str) -> std::io::Result<()> {
    write_atomic(path, contents, true, None)
}

/// Atomically replaces a regular file only if it still has the expected bytes
/// immediately before the final rename.
pub(crate) fn atomic_write_if_unchanged(
    path: &Path,
    expected: &str,
    contents: &str,
) -> std::io::Result<()> {
    write_atomic(path, contents, false, Some(expected))
}

pub(crate) fn remove_file_if_unchanged(path: &Path, expected: &str) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to remove unsafe file path",
        ));
    }
    let current = fs::read(path)?;
    if current != expected.as_bytes() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "file changed before removal",
        ));
    }
    fs::remove_file(path)
}

fn write_atomic(
    path: &Path,
    contents: &str,
    private: bool,
    expected: Option<&str>,
) -> std::io::Result<()> {
    write_atomic_using(
        path,
        contents,
        private,
        expected,
        |file, contents| {
            file.write_all(contents.as_bytes())
                .and_then(|()| file.sync_all())
        },
        || Ok(()),
    )
}

#[cfg(test)]
pub(crate) fn write_atomic_with(
    path: &Path,
    contents: &str,
    private: bool,
    expected: Option<&str>,
    before_replace: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    write_atomic_using(
        path,
        contents,
        private,
        expected,
        |file, contents| {
            file.write_all(contents.as_bytes())
                .and_then(|()| file.sync_all())
        },
        before_replace,
    )
}

#[cfg(test)]
pub(crate) fn write_atomic_with_partial_write_failure(
    path: &Path,
    contents: &str,
    bytes_before_failure: usize,
) -> std::io::Result<()> {
    write_atomic_using(
        path,
        contents,
        false,
        None,
        |file, contents| {
            let prefix_len = bytes_before_failure.min(contents.len());
            file.write_all(&contents.as_bytes()[..prefix_len])?;
            Err(std::io::Error::other(
                "simulated storage-full write failure",
            ))
        },
        || Ok(()),
    )
}

fn write_atomic_using(
    path: &Path,
    contents: &str,
    private: bool,
    expected: Option<&str>,
    write_contents: impl FnOnce(&mut fs::File, &str) -> std::io::Result<()>,
    before_replace: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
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
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Keep replacement contents private while they are being written.
        // Existing permissions are restored immediately before rename.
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
    let write_result = write_contents(&mut file, contents);
    let result = write_result.and_then(|()| {
        before_replace()?;
        let permissions = if let Some(expected) = expected {
            let metadata = fs::symlink_metadata(path)?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "refusing to replace unsafe file path",
                ));
            }
            if fs::read(path)? != expected.as_bytes() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "file changed before atomic replacement",
                ));
            }
            Some(metadata.permissions())
        } else {
            existing_permissions.filter(|_| !private)
        };
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        fs::rename(&temp, path)?;
        Ok(())
    });
    drop(file);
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
