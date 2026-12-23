//! Native release artifact build.
//!
//! Workspace, configuration, and destination preconditions are checked before
//! Cargo runs, so a rejected request never starts a build.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    dev,
    output::{Signal, human_status, stdout_line},
};

use super::{DeployError, ensure_new_output};

pub(super) async fn build(
    root: &Path,
    package: Option<&str>,
    bin: Option<&str>,
    output: Option<&Path>,
    dry_run: bool,
    json: bool,
) -> Result<(), DeployError> {
    let root = validate_workspace(root)?;
    validate_config(&root)?;
    if let Some(output) = output {
        ensure_new_output(output)?;
    }
    if dry_run {
        return emit(&manifest(package, bin, None, output, true), json);
    }
    let executable = dev::build(&root, package, bin, true)
        .await
        .map_err(DeployError::Build)?;
    let artifact = match output {
        Some(output) => Some(install_binary(&executable, output)?),
        None => None,
    };
    emit(
        &manifest(package, bin, Some(&executable), artifact.as_deref(), false),
        json,
    )
}

fn validate_workspace(root: &Path) -> Result<PathBuf, DeployError> {
    let root = root
        .canonicalize()
        .map_err(|error| DeployError::io(root, error))?;
    if !root.join("Cargo.toml").is_file() {
        return Err(DeployError::Workspace(root));
    }
    Ok(root)
}

fn validate_config(root: &Path) -> Result<(), DeployError> {
    let config = root.join("axvora.toml");
    if config
        .try_exists()
        .map_err(|error| DeployError::io(&config, error))?
    {
        crate::config::load_application_config(&config).map_err(DeployError::Config)?;
    }
    Ok(())
}

fn install_binary(source: &Path, output: &Path) -> Result<PathBuf, DeployError> {
    let permissions = fs::metadata(source)
        .map_err(|error| DeployError::io(source, error))?
        .permissions();
    let mut reader = fs::File::open(source).map_err(|error| DeployError::io(source, error))?;
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| DeployError::io(output, error))?;
    let result = io::copy(&mut reader, &mut writer)
        .and_then(|_| writer.sync_all())
        .and_then(|_| fs::set_permissions(output, permissions));
    drop(writer);
    if let Err(error) = result {
        let _ = fs::remove_file(output);
        return Err(DeployError::io(output, error));
    }
    Ok(output.to_owned())
}

fn manifest(
    package: Option<&str>,
    bin: Option<&str>,
    executable: Option<&Path>,
    artifact: Option<&Path>,
    planned: bool,
) -> serde_json::Value {
    let binary = bin.map(str::to_owned).or_else(|| {
        executable
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
    });
    serde_json::json!({
        "target": "native",
        "profile": "release",
        "package": package,
        "binary": binary,
        "executable": executable.map(|path| path.display().to_string()),
        "artifact": artifact.map(|path| path.display().to_string()),
        "planned": planned,
    })
}

fn emit(manifest: &serde_json::Value, json: bool) -> Result<(), DeployError> {
    if json {
        let rendered = serde_json::to_string_pretty(manifest)
            .map_err(|error| DeployError::Write(error.to_string()))?;
        return stdout_line(&rendered).map_err(DeployError::Write);
    }
    let path = manifest["artifact"]
        .as_str()
        .or_else(|| manifest["executable"].as_str())
        .unwrap_or("target/release");
    human_status(
        Signal::Success,
        &format!("Native release artifact ready: {path}"),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(directory: &Path) {
        fs::write(
            directory.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = []\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn manifest_is_machine_readable_and_redacted() {
        let value = manifest(
            Some("orders"),
            None,
            Some(Path::new("/app/target/release/orders-api")),
            Some(Path::new("dist/orders-api")),
            false,
        );
        assert_eq!(value["target"], "native");
        assert_eq!(value["profile"], "release");
        assert_eq!(value["package"], "orders");
        assert_eq!(value["binary"], "orders-api");
        assert_eq!(value["artifact"], "dist/orders-api");
        assert_eq!(value["planned"], false);
        let text = value.to_string();
        assert!(!text.to_ascii_lowercase().contains("secret"));
        assert!(!text.to_ascii_lowercase().contains("password"));
    }

    #[tokio::test]
    async fn missing_workspace_fails_before_building() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let output = directory.path().join("app");
        let result = build(
            directory.path(),
            None,
            Some("app"),
            Some(&output),
            false,
            false,
        )
        .await;
        assert!(matches!(result, Err(DeployError::Workspace(_))));
        assert!(!output.exists());
    }

    #[tokio::test]
    async fn invalid_configuration_fails_before_building() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        workspace(directory.path());
        fs::write(
            directory.path().join("axvora.toml"),
            "application = false\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let output = directory.path().join("app");
        let result = build(
            directory.path(),
            None,
            Some("app"),
            Some(&output),
            false,
            false,
        )
        .await;
        assert!(matches!(result, Err(DeployError::Config(_))));
        assert!(!output.exists());
    }

    #[tokio::test]
    async fn existing_output_fails_before_building() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        workspace(directory.path());
        let output = directory.path().join("app");
        fs::write(&output, "existing").unwrap_or_else(|error| panic!("{error}"));
        let result = build(
            directory.path(),
            None,
            Some("app"),
            Some(&output),
            false,
            false,
        )
        .await;
        assert!(matches!(result, Err(DeployError::OutputExists(_))));
        assert_eq!(fs::read_to_string(&output).unwrap_or_default(), "existing");
    }

    #[test]
    fn install_binary_copies_without_overwriting() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let source = directory.path().join("target-binary");
        fs::write(&source, b"binary").unwrap_or_else(|error| panic!("{error}"));
        let output = directory.path().join("installed");
        let installed = install_binary(&source, &output)
            .unwrap_or_else(|error| panic!("install should succeed: {error}"));
        assert_eq!(installed, output);
        assert_eq!(fs::read(&output).unwrap_or_default(), b"binary");
        assert!(install_binary(&source, &output).is_err());
        assert_eq!(fs::read(&output).unwrap_or_default(), b"binary");
    }

    #[cfg(unix)]
    #[test]
    fn install_binary_preserves_executable_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let source = directory.path().join("target-binary");
        fs::write(&source, b"binary").unwrap_or_else(|error| panic!("{error}"));
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|error| panic!("{error}"));
        let output = directory.path().join("installed");
        install_binary(&source, &output)
            .unwrap_or_else(|error| panic!("install should succeed: {error}"));
        let mode = fs::metadata(&output)
            .unwrap_or_else(|error| panic!("{error}"))
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}
