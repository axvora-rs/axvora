use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use tokio::time::sleep;

type Snapshot = BTreeMap<PathBuf, (u64, SystemTime)>;

pub(super) fn parse_ignore_paths(
    root: &Path,
    requested: &[PathBuf],
) -> Result<Vec<PathBuf>, String> {
    let mut ignored = Vec::new();
    for path in requested {
        if path.is_absolute()
            || path.as_os_str().is_empty()
            || path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!(
                "ignore path must be a non-empty relative path without `.` or `..`: {}",
                path.display()
            ));
        }
        let path = root.join(path);
        if !ignored.contains(&path) {
            ignored.push(path);
        }
    }
    Ok(ignored)
}

pub(super) async fn settle_changes(
    root: &Path,
    mut snapshot: Snapshot,
    interval: Duration,
    debounce: Duration,
    ignored_paths: &[PathBuf],
) -> Result<Snapshot, String> {
    if debounce.is_zero() {
        return Ok(snapshot);
    }
    let mut quiet_since = Instant::now();
    loop {
        let remaining = debounce.saturating_sub(quiet_since.elapsed());
        if remaining.is_zero() {
            return Ok(snapshot);
        }
        sleep(interval.min(remaining)).await;
        let next = workspace_snapshot(root, ignored_paths)?;
        if next != snapshot {
            snapshot = next;
            quiet_since = Instant::now();
        }
    }
}

pub(super) fn workspace_snapshot(
    root: &Path,
    ignored_paths: &[PathBuf],
) -> Result<Snapshot, String> {
    let mut snapshot = Snapshot::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("{}: {error}", directory.display()))?;
            let path = entry.path();
            if ignored_paths
                .iter()
                .any(|ignored| path.starts_with(ignored))
            {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                let name = entry.file_name();
                if !matches!(
                    name.to_str(),
                    Some(
                        ".git"
                            | "target"
                            | "node_modules"
                            | ".axvora"
                            | "build"
                            | "dist"
                            | ".next"
                            | ".cache"
                            | "coverage"
                            | "artifacts"
                    )
                ) {
                    directories.push(path);
                }
            } else if metadata.is_file() && watched_extension(&path) {
                let modified = metadata.modified().map_err(|error| {
                    format!("{}: cannot read modification time: {error}", path.display())
                })?;
                snapshot.insert(path, (metadata.len(), modified));
            }
        }
        if snapshot.len() > 25_000 || directories.len() > 2_000 {
            return Err(
                "workspace watch limit exceeded (25,000 files / 2,000 directories)".to_owned(),
            );
        }
    }
    Ok(snapshot)
}

pub(super) fn watched_extension(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("rs" | "toml" | "lock" | "sql" | "json" | "yaml" | "yml" | "proto")
    )
}
