//! Typed deployment failures with actionable remediation.
//!
//! Every variant names the invalid input and what to change. Errors never
//! carry secrets or file contents, only paths and bounded reasons.

use std::{
    fmt, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(crate) enum DeployError {
    /// The container port is outside the range accepted by Docker.
    Port(u16),
    /// The selected binary name is not a safe executable name.
    Bin(String),
    /// A runtime asset is absolute, escaping, symlinked, or missing.
    RuntimePath { path: PathBuf, reason: String },
    /// A referenced path (Dockerfile, manifest) is not a safe relative path.
    RelativePath { path: PathBuf, reason: String },
    /// The output path already exists; deployment artifacts are never overwritten.
    OutputExists(PathBuf),
    /// The output path's parent directory is missing.
    OutputParent(PathBuf),
    /// The command was run outside a Cargo workspace.
    Workspace(PathBuf),
    /// `axvora.toml` exists but does not parse or validate.
    Config(String),
    /// The container image tag is empty or contains unsafe characters.
    ImageTag(String),
    /// Docker is not installed or its daemon is not reachable.
    Docker(String),
    /// A requested compose dependency service is unknown or the list is empty.
    Services(String),
    /// A filesystem operation failed.
    Io { path: PathBuf, source: io::Error },
    /// Writing a generated artifact failed.
    Write(String),
    /// Cargo or Docker reported a build failure.
    Build(String),
}

impl DeployError {
    pub(super) fn io(path: impl AsRef<Path>, source: io::Error) -> Self {
        Self::Io {
            path: path.as_ref().to_owned(),
            source,
        }
    }
}

impl std::error::Error for DeployError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl fmt::Display for DeployError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Port(port) => write!(
                formatter,
                "invalid container port {port}: use a value between 1 and 65535"
            ),
            Self::Bin(bin) => write!(
                formatter,
                "invalid binary name `{bin}`: use ASCII letters, digits, '-' or '_'"
            ),
            Self::RuntimePath { path, reason } => write!(
                formatter,
                "invalid runtime asset `{}`: {reason}",
                path.display()
            ),
            Self::RelativePath { path, reason } => {
                write!(formatter, "invalid path `{}`: {reason}", path.display())
            }
            Self::OutputExists(path) => write!(
                formatter,
                "refusing to overwrite existing path: {}; choose a new --output path",
                path.display()
            ),
            Self::OutputParent(path) => write!(
                formatter,
                "output directory does not exist: {}; create it first",
                path.display()
            ),
            Self::Workspace(path) => write!(
                formatter,
                "{} is not a Cargo workspace; run the command from the application root or pass a project directory",
                path.display()
            ),
            Self::Config(reason) => {
                write!(formatter, "invalid application configuration: {reason}")
            }
            Self::ImageTag(tag) => write!(
                formatter,
                "invalid image tag `{tag}`: use a non-empty name such as `axvora-app:latest`"
            ),
            Self::Docker(reason) => write!(
                formatter,
                "Docker is unavailable: {reason}; install and start Docker, or omit --build to only generate the Dockerfile"
            ),
            Self::Services(reason) => write!(formatter, "{reason}"),
            Self::Io { path, source } => {
                write!(formatter, "{}: {source}", path.display())
            }
            Self::Write(reason) => {
                write!(formatter, "failed to write deployment artifact: {reason}")
            }
            Self::Build(reason) => write!(formatter, "{reason}"),
        }
    }
}
