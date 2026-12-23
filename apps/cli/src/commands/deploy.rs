//! Deployment artifact generation for native, OCI container, and Compose targets.
//!
//! Every target validates its complete plan before it writes a file or starts a
//! build, so an invalid configuration never leaves a partial deployment behind.
//! The CLI only creates reviewable artifacts; it never pushes or deploys them.

use std::{fs, path::Path};

use crate::cli::DeployCommand;

mod compose;
mod dockerfile;
mod error;
mod native;

pub(crate) use error::DeployError;

pub(super) async fn execute(command: DeployCommand) -> Result<(), String> {
    let result = match command {
        DeployCommand::Dockerfile {
            output,
            bin,
            port,
            copy_paths,
        } => dockerfile::generate(&output, bin.as_deref(), port, &copy_paths),
        DeployCommand::Container {
            dockerfile,
            bin,
            port,
            copy_paths,
            tag,
            build,
        } => {
            dockerfile::container(&dockerfile, bin.as_deref(), port, &copy_paths, &tag, build).await
        }
        DeployCommand::Compose {
            services,
            output,
            dockerfile,
            port,
        } => compose::generate(&services, output.as_deref(), &dockerfile, port),
        DeployCommand::Native {
            package,
            bin,
            output,
            dry_run,
            json,
        } => {
            native::build(
                Path::new("."),
                package.as_deref(),
                bin.as_deref(),
                output.as_deref(),
                dry_run,
                json,
            )
            .await
        }
    };
    result.map_err(|error| error.to_string())
}

fn validate_bin(bin: &str) -> Result<String, DeployError> {
    if bin.is_empty()
        || bin.starts_with('-')
        || !bin
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(DeployError::Bin(bin.to_owned()));
    }
    Ok(bin.to_owned())
}

/// Accepts only an existing relative path inside the build context.
fn validate_existing_runtime_path(path: &Path) -> Result<String, DeployError> {
    let relative = validate_relative_reference(path)?;
    let metadata = fs::symlink_metadata(path).map_err(|error| DeployError::RuntimePath {
        path: path.to_owned(),
        reason: error.to_string(),
    })?;
    if metadata.file_type().is_symlink() {
        return Err(DeployError::RuntimePath {
            path: path.to_owned(),
            reason: "refusing a symlinked runtime asset".to_owned(),
        });
    }
    Ok(relative)
}

/// Accepts a relative path that does not need to exist yet (for example a
/// Dockerfile referenced by a compose topology).
fn validate_relative_reference(path: &Path) -> Result<String, DeployError> {
    use std::path::Component;

    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(DeployError::RelativePath {
            path: path.to_owned(),
            reason: "use a relative path without `..`".to_owned(),
        });
    }
    let normalized = path.to_string_lossy().replace('\\', "/");
    if normalized
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(DeployError::RelativePath {
            path: path.to_owned(),
            reason: "paths must not contain whitespace or control characters".to_owned(),
        });
    }
    Ok(normalized)
}

/// Refuses to overwrite an existing path and requires the parent directory.
fn ensure_new_output(path: &Path) -> Result<(), DeployError> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Err(DeployError::OutputExists(path.to_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(DeployError::io(path, error)),
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        return Err(DeployError::OutputParent(parent.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_names_reject_paths_and_flags() {
        assert_eq!(validate_bin("sales-api").ok().as_deref(), Some("sales-api"));
        assert!(validate_bin("../escape").is_err());
        assert!(validate_bin("--help").is_err());
        assert!(validate_bin("").is_err());
    }

    #[test]
    fn runtime_paths_must_be_existing_relative_paths() {
        assert_eq!(
            validate_existing_runtime_path(Path::new("src"))
                .ok()
                .as_deref(),
            Some("src")
        );
        assert!(validate_existing_runtime_path(Path::new("../escape")).is_err());
        assert!(validate_existing_runtime_path(Path::new("/absolute")).is_err());
        assert!(validate_existing_runtime_path(Path::new("missing")).is_err());
        assert!(validate_existing_runtime_path(Path::new(".")).is_err());
    }

    #[test]
    fn relative_references_need_not_exist_but_must_stay_inside_the_context() {
        assert_eq!(
            validate_relative_reference(Path::new("deploy/Dockerfile"))
                .ok()
                .as_deref(),
            Some("deploy/Dockerfile")
        );
        assert!(validate_relative_reference(Path::new("../Dockerfile")).is_err());
        assert!(validate_relative_reference(Path::new("/etc/Dockerfile")).is_err());
        assert!(validate_relative_reference(Path::new("")).is_err());
        assert!(validate_relative_reference(Path::new("a b/Dockerfile")).is_err());
    }

    #[test]
    fn output_paths_are_never_overwritten() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let existing = directory.path().join("Dockerfile");
        fs::write(&existing, "user content").unwrap_or_else(|error| panic!("{error}"));
        assert!(matches!(
            ensure_new_output(&existing),
            Err(DeployError::OutputExists(_))
        ));
        assert_eq!(
            fs::read_to_string(&existing).unwrap_or_default(),
            "user content"
        );
        let missing_parent = directory.path().join("missing/Dockerfile");
        assert!(matches!(
            ensure_new_output(&missing_parent),
            Err(DeployError::OutputParent(_))
        ));
        let fresh = directory.path().join("Dockerfile.new");
        assert!(ensure_new_output(&fresh).is_ok());
    }
}
