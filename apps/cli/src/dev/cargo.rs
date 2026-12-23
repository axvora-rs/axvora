use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use tokio::process::Command;

use super::super::output::{Signal, human_line, human_status};

#[derive(serde::Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
    #[serde(default)]
    workspace_default_members: Vec<String>,
}

#[derive(serde::Deserialize)]
struct CargoPackage {
    id: String,
    name: String,
    manifest_path: PathBuf,
    targets: Vec<CargoTarget>,
}

#[derive(serde::Deserialize)]
struct CargoTarget {
    name: String,
    kind: Vec<String>,
}

#[derive(serde::Deserialize)]
struct CargoMessage {
    reason: CargoMessageReason,
    message: Option<CargoCompilerMessage>,
    target: Option<CargoArtifactTarget>,
    executable: Option<PathBuf>,
    stdout: Option<String>,
    event: Option<String>,
    name: Option<String>,
}

#[derive(serde::Deserialize)]
struct CargoCompilerMessage {
    rendered: Option<String>,
}

#[derive(serde::Deserialize)]
struct CargoArtifactTarget {
    name: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
enum CargoMessageReason {
    CompilerMessage,
    CompilerArtifact,
    BuildFinished,
    Test,
    #[serde(other)]
    Other,
}

/// Local project configuration written by `axvora new` in source-checkout
/// mode. Passing it to Cargo keeps peer crates resolving from the checkout.
pub(super) fn project_config(directory: &Path) -> Option<PathBuf> {
    let config = directory.join(".cargo/config.toml");
    config.is_file().then_some(config)
}

pub(super) async fn run_cargo_tests(
    root: &Path,
    package: Option<&str>,
    config: Option<&Path>,
) -> Result<(), String> {
    let mut command = Command::new("cargo");
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    command.args(["test", "--message-format=json"]);
    match package {
        Some(package) => {
            command.args(["--package", package]);
        }
        None => {
            command.arg("--workspace");
        }
    }
    let output = super::group::output(
        command
            .current_dir(root)
            .env("CARGO_TERM_COLOR", "never")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )
    .await
    .map_err(|error| format!("failed to run cargo test: {error}"))?;

    let mut saw_diagnostic = false;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(message) = serde_json::from_str::<CargoMessage>(line) else {
            human_line(line);
            saw_diagnostic = true;
            continue;
        };
        match message.reason {
            CargoMessageReason::CompilerMessage => {
                if let Some(rendered) = message.message.and_then(|message| message.rendered) {
                    human_line(rendered.trim_end());
                    saw_diagnostic = true;
                }
            }
            CargoMessageReason::Test => {
                if let (Some(event), Some(name)) = (message.event, message.name) {
                    human_line(&format!("test {event}: {name}"));
                }
            }
            CargoMessageReason::CompilerArtifact
            | CargoMessageReason::BuildFinished
            | CargoMessageReason::Other => {}
        }
    }
    if !output.status.success() {
        if !saw_diagnostic {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
                if let Ok(message) = serde_json::from_str::<CargoMessage>(line) {
                    if let Some(rendered) = message.stdout {
                        human_line(rendered.trim_end());
                    }
                } else {
                    human_line(line);
                }
            }
        }
        return Err("workspace tests failed".to_owned());
    }
    human_status(Signal::Success, "Workspace tests passed");
    Ok(())
}

pub(super) struct Application {
    pub directory: PathBuf,
    package: String,
    binary: String,
}

pub(super) async fn discover(
    root: &Path,
    selected_package: Option<&str>,
    selected_bin: Option<&str>,
) -> Result<Application, String> {
    let manifest = root.join("Cargo.toml");
    let metadata = super::group::output(
        Command::new("cargo")
            .args([
                "metadata",
                "--format-version=1",
                "--no-deps",
                "--manifest-path",
            ])
            .arg(&manifest)
            .current_dir(root)
            .stderr(Stdio::piped()),
    )
    .await
    .map_err(|error| format!("failed to inspect Cargo targets: {error}"))?;
    if !metadata.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&metadata.stderr).trim()
        ));
    }
    let metadata: CargoMetadata = serde_json::from_slice(&metadata.stdout)
        .map_err(|error| format!("cargo metadata returned invalid JSON: {error}"))?;
    select_application(&metadata, &manifest, selected_package, selected_bin)
}

fn select_application(
    metadata: &CargoMetadata,
    manifest: &Path,
    selected_package: Option<&str>,
    selected_bin: Option<&str>,
) -> Result<Application, String> {
    let package = if let Some(name) = selected_package {
        metadata
            .packages
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| format!("unknown workspace package `{name}`"))?
    } else if let Some(package) = metadata
        .packages
        .iter()
        .find(|p| p.manifest_path == manifest)
    {
        package
    } else {
        let mut candidates = metadata.packages.iter().filter(|p| {
            metadata.workspace_default_members.contains(&p.id)
                && p.targets.iter().any(|t| {
                    t.kind.iter().any(|k| k == "bin")
                        && selected_bin.is_none_or(|name| name == t.name)
                })
        });
        let Some(package) = candidates.next() else {
            return Err("no matching default application; select --package <name>".into());
        };
        if candidates.next().is_some() {
            return Err("multiple workspace applications; select --package <name>".into());
        }
        package
    };
    let target = select_binary(package, selected_bin)?;
    Ok(Application {
        directory: package
            .manifest_path
            .parent()
            .ok_or("missing package directory")?
            .to_owned(),
        package: package.name.clone(),
        binary: target.name.clone(),
    })
}

fn select_binary<'a>(
    package: &'a CargoPackage,
    selected_bin: Option<&str>,
) -> Result<&'a CargoTarget, String> {
    let package_name = package.name.as_str();
    let binaries = package
        .targets
        .iter()
        .filter(|target| target.kind.iter().any(|kind| kind == "bin"))
        .collect::<Vec<_>>();
    let target = match selected_bin {
        Some(name) => binaries
            .iter()
            .find(|target| target.name == name)
            .copied()
            .ok_or_else(|| format!("binary `{name}` was not found in package `{package_name}`"))?,
        None if binaries.len() == 1 => binaries[0],
        None if binaries.is_empty() => {
            return Err(format!("package `{package_name}` has no binary target"));
        }
        None => {
            let names = binaries
                .iter()
                .map(|target| target.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "package `{package_name}` has multiple binaries ({names}); select one with `axvora dev --bin <name>`"
            ));
        }
    };
    Ok(target)
}

pub(super) async fn build_application(
    root: &Path,
    app: &Application,
    release: bool,
    config: Option<&Path>,
) -> Result<PathBuf, String> {
    let manifest = root.join("Cargo.toml");
    let package_name = app.package.as_str();
    let target_name = app.binary.as_str();
    let mut command = Command::new("cargo");
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    command
        .args(["build", "--manifest-path"])
        .arg(&manifest)
        .args(["--package", package_name, "--bin", target_name])
        .arg("--message-format=json");
    if release {
        command.arg("--release");
    }
    let output = super::group::output(
        command
            .current_dir(root)
            .env("CARGO_TERM_COLOR", "never")
            .stderr(Stdio::piped()),
    )
    .await
    .map_err(|error| format!("failed to build application binary: {error}"))?;
    let mut executable = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(message) = serde_json::from_str::<CargoMessage>(line) else {
            human_line(line);
            continue;
        };
        match message.reason {
            CargoMessageReason::CompilerMessage => {
                if let Some(rendered) = message.message.and_then(|message| message.rendered) {
                    human_line(rendered.trim_end());
                }
            }
            CargoMessageReason::CompilerArtifact
                if message
                    .target
                    .as_ref()
                    .is_some_and(|target| target.name == target_name) =>
            {
                executable = message.executable;
            }
            CargoMessageReason::CompilerArtifact
            | CargoMessageReason::BuildFinished
            | CargoMessageReason::Test
            | CargoMessageReason::Other => {}
        }
    }
    if !output.status.success() {
        return Err(format!(
            "cargo build failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    executable.ok_or_else(|| {
        "cargo build succeeded without reporting the application executable".to_owned()
    })
}
