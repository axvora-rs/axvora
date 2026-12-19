use axvora_core::ServiceDescriptor;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn service_manifests() -> Result<Vec<(PathBuf, ServiceDescriptor)>, String> {
    service_manifests_at(Path::new("."))
}

pub(crate) fn service_manifests_at(
    application_root: &Path,
) -> Result<Vec<(PathBuf, ServiceDescriptor)>, String> {
    let root = application_root.join("services");
    let root_metadata = match fs::symlink_metadata(&root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", root.display())),
    };
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err(format!(
            "refusing unsafe services directory: {}",
            root.display()
        ));
    }
    let entries = fs::read_dir(&root).map_err(|error| format!("{}: {error}", root.display()))?;
    let mut services = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let service_dir = entry.path();
        let metadata = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", service_dir.display()))?;
        if metadata.is_symlink() {
            return Err(format!(
                "refusing symlinked service path: {}",
                service_dir.display()
            ));
        }
        if !metadata.is_dir() {
            continue;
        }
        let manifest = service_dir.join("service.toml");
        let manifest_metadata = match fs::symlink_metadata(&manifest) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", manifest.display())),
        };
        if manifest_metadata.file_type().is_symlink() || !manifest_metadata.is_file() {
            return Err(format!(
                "refusing unsafe service manifest: {}",
                manifest.display()
            ));
        }
        let content = fs::read_to_string(&manifest)
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let descriptor: ServiceDescriptor =
            toml::from_str(&content).map_err(|error| format!("{}: {error}", manifest.display()))?;
        services.push((manifest, descriptor));
    }
    services.sort_by(|left, right| left.1.id.cmp(&right.1.id));
    Ok(services)
}
