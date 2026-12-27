use std::{fs, path::Path};

/// Composition resources must have one filesystem name so ownership cannot be
/// shared through a hard link outside the managed application path.
pub(super) fn ensure_managed_regular_file(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "refusing unsafe composition resource: {}",
            path.display()
        ));
    }
    if has_multiple_links(&metadata)? {
        return Err(format!(
            "refusing hard-linked composition resource: {}",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn has_multiple_links(metadata: &fs::Metadata) -> Result<bool, String> {
    use std::os::unix::fs::MetadataExt;
    Ok(metadata.nlink() > 1)
}

#[cfg(not(unix))]
fn has_multiple_links(_metadata: &fs::Metadata) -> Result<bool, String> {
    Err("composition is unavailable because this platform cannot safely verify resource hard-link counts".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn refuses_hard_linked_resources() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let managed = directory.path().join("Cargo.toml");
        let external_name = directory.path().join("developer-copy.toml");
        fs::write(&managed, "[package]\nname = \"app\"\n")?;
        fs::hard_link(&managed, &external_name)?;

        assert!(ensure_managed_regular_file(&managed).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn accepts_an_unlinked_regular_file() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let managed = directory.path().join("Cargo.toml");
        fs::write(&managed, "[package]\nname = \"app\"\n")?;

        ensure_managed_regular_file(&managed)?;
        Ok(())
    }

    #[cfg(not(unix))]
    #[test]
    fn refuses_resources_when_link_count_cannot_be_verified()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let managed = directory.path().join("Cargo.toml");
        fs::write(&managed, "[package]\nname = \"app\"\n")?;

        assert!(ensure_managed_regular_file(&managed).is_err());
        Ok(())
    }
}
