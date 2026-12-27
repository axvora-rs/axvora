use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use super::super::path::ensure_managed_regular_file;

pub(super) fn checked_path(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("composition journal contains an unsafe resource path".to_owned());
    }
    let target = root.join(relative);
    let parent = target
        .parent()
        .ok_or("composition journal resource has no parent")?
        .canonicalize()
        .map_err(|error| format!("{}: {error}", target.display()))?;
    if parent.strip_prefix(root).is_err() {
        return Err(format!(
            "composition resource escaped the application root: {}",
            target.display()
        ));
    }
    match fs::symlink_metadata(&target) {
        Ok(_) => ensure_managed_regular_file(&target)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", target.display())),
    }
    Ok(target)
}

pub(super) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            ensure_managed_regular_file(path)?;
            fs::read(path)
                .map(Some)
                .map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
