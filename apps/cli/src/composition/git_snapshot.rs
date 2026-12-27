use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Identifies the Git revision and branch that a composition plan inspected.
/// The snapshot is read directly from Git metadata; no Git process or network
/// access is required.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct GitSnapshot {
    #[serde(skip)]
    repository_root: PathBuf,
    head: String,
    revision: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "state", content = "snapshot", rename_all = "snake_case")]
pub(crate) enum GitSnapshotState {
    NotRepository,
    Repository(GitSnapshot),
}

impl GitSnapshot {
    pub(crate) fn same_git_state(&self, other: &Self) -> bool {
        self.head == other.head && self.revision == other.revision
    }

    pub(crate) fn capture(application_root: &Path) -> Result<Option<Self>, String> {
        let Some((repository_root, marker)) = find_git_marker(application_root)? else {
            return Ok(None);
        };
        let git_dir = resolve_git_directory(&marker)?;
        let common_dir = resolve_common_directory(&git_dir)?;
        let head_path = git_dir.join("HEAD");
        let head = read_control_file(&head_path)?;
        let head = head.trim().to_owned();
        if head.is_empty() {
            return Err(format!("{}: Git HEAD is empty", head_path.display()));
        }
        let revision = if let Some(reference) = head.strip_prefix("ref: ") {
            let reference_path = safe_reference_path(reference)?;
            match read_optional_control_file(&common_dir.join(reference_path))? {
                Some(revision) => Some(parse_revision(&revision)?),
                None => packed_revision(&common_dir, reference)?,
            }
        } else {
            Some(parse_revision(&head)?)
        };
        Ok(Some(Self {
            repository_root,
            head,
            revision,
        }))
    }
}

fn find_git_marker(application_root: &Path) -> Result<Option<(PathBuf, PathBuf)>, String> {
    for ancestor in application_root.ancestors() {
        let marker = ancestor.join(".git");
        match fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "{}: refusing a symlinked Git metadata marker",
                    marker.display()
                ));
            }
            Ok(metadata) if metadata.is_dir() || metadata.is_file() => {
                let root = ancestor
                    .canonicalize()
                    .map_err(|error| format!("{}: {error}", ancestor.display()))?;
                return Ok(Some((root, marker)));
            }
            Ok(_) => {
                return Err(format!(
                    "{}: Git metadata marker is not a regular file or directory",
                    marker.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", marker.display())),
        }
    }
    Ok(None)
}

fn resolve_git_directory(marker: &Path) -> Result<PathBuf, String> {
    let metadata =
        fs::symlink_metadata(marker).map_err(|error| format!("{}: {error}", marker.display()))?;
    if metadata.is_dir() {
        return marker
            .canonicalize()
            .map_err(|error| format!("{}: {error}", marker.display()));
    }
    let contents = read_control_file(marker)?;
    let path = contents
        .trim()
        .strip_prefix("gitdir: ")
        .ok_or_else(|| format!("{}: invalid Git worktree metadata", marker.display()))?;
    let path = PathBuf::from(path);
    let path = if path.is_absolute() {
        path
    } else {
        marker
            .parent()
            .ok_or_else(|| format!("{}: Git marker has no parent", marker.display()))?
            .join(path)
    };
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn resolve_common_directory(git_dir: &Path) -> Result<PathBuf, String> {
    let path = git_dir.join("commondir");
    let Some(relative) = read_optional_control_file(&path)? else {
        return Ok(git_dir.to_path_buf());
    };
    let relative = PathBuf::from(relative.trim());
    let common = if relative.is_absolute() {
        relative
    } else {
        git_dir.join(relative)
    };
    common
        .canonicalize()
        .map_err(|error| format!("{}: {error}", common.display()))
}

fn safe_reference_path(reference: &str) -> Result<PathBuf, String> {
    let path = Path::new(reference);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("Git HEAD contains an unsafe reference path".to_owned());
    }
    Ok(path.to_path_buf())
}

fn packed_revision(common_dir: &Path, reference: &str) -> Result<Option<String>, String> {
    let path = common_dir.join("packed-refs");
    let Some(contents) = read_optional_control_file(&path)? else {
        return Ok(None);
    };
    for line in contents.lines() {
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let Some((revision, name)) = line.split_once(' ') else {
            return Err(format!("{}: invalid packed Git reference", path.display()));
        };
        if name == reference {
            return parse_revision(revision).map(Some);
        }
    }
    Ok(None)
}

fn parse_revision(revision: &str) -> Result<String, String> {
    let revision = revision.trim();
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("Git HEAD points to an invalid revision".to_owned());
    }
    Ok(revision.to_ascii_lowercase())
}

fn read_control_file(path: &Path) -> Result<String, String> {
    read_optional_control_file(path)?.ok_or_else(|| format!("{}: file is missing", path.display()))
}

fn read_optional_control_file(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(format!(
            "{}: refusing non-regular Git metadata",
            path.display()
        )),
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests;
