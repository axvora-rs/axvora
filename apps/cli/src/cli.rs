use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "axvora",
    about = "Build, inspect, and manage AXVORA applications",
    before_help = "  AXVORA / SYSTEMS\n  Backend engineering, without the ceremony.",
    after_help = "No magic. Just engineering.",
    color = clap::ColorChoice::Auto
)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) command: Command,
}

#[derive(Debug, Subcommand)]
pub(super) enum Command {
    /// Create a standalone AXVORA application project.
    New {
        name: String,
        #[arg(long, default_value = ".")]
        directory: PathBuf,
        /// Configure a local SQLite database and isolated lifecycle tests.
        #[arg(long)]
        sqlite: bool,
        /// Use a local runtime checkout with development request tracing.
        #[arg(long)]
        runtime_path: Option<PathBuf>,
    },
    /// Check the current application manifest, configuration, and service graph.
    Doctor {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        /// Print a machine-readable JSON report.
        #[arg(long)]
        json: bool,
    },
    /// Run the current application with watched rebuilds, tests, and readiness checks.
    Dev {
        /// Filesystem polling interval in milliseconds.
        #[arg(long, default_value_t = 400, value_parser = clap::value_parser!(u64).range(100..=5000))]
        interval_ms: u64,
        /// Quiet period after the last source change before checking tests and rebuilding.
        #[arg(long, default_value_t = 250, value_parser = clap::value_parser!(u64).range(0..=10000))]
        debounce_ms: u64,
        /// Ignore a relative path under the application root; may be supplied more than once.
        #[arg(long = "ignore", value_name = "PATH", action = clap::ArgAction::Append)]
        ignore_paths: Vec<PathBuf>,
        /// Select a workspace member by Cargo package name.
        #[arg(short, long)]
        package: Option<String>,
        /// Select the application binary when the package declares more than one.
        #[arg(long)]
        bin: Option<String>,
    },
    /// Run workspace tests with bounded Cargo output.
    Test {
        /// Test one workspace package instead of the whole workspace.
        #[arg(long)]
        package: Option<String>,
    },
    /// Build the selected application binary.
    Build {
        /// Select a workspace member by Cargo package name.
        #[arg(long)]
        package: Option<String>,
        /// Select the application binary when the package declares more than one.
        #[arg(long)]
        bin: Option<String>,
        /// Build with the release profile.
        #[arg(long)]
        release: bool,
    },
    /// Add a capability to the current AXVORA application.
    Add {
        #[command(subcommand)]
        command: AddCommand,
    },
    /// Remove one configured application capability.
    Remove {
        #[command(subcommand)]
        command: RemoveCommand,
    },
    /// Recover an interrupted local composition transaction.
    Recover {
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
    /// Validate AXVORA module metadata without loading code or artifacts.
    Module {
        #[command(subcommand)]
        command: ModuleCommand,
    },
    /// Validate the application configuration file.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Inspect optional AI configuration without activating providers.
    #[cfg(feature = "ai-config")]
    Ai {
        #[command(subcommand)]
        command: AiCommand,
    },
    /// Inspect cryptographic policy and inventory without performing crypto operations.
    #[cfg(feature = "crypto-config")]
    Crypto {
        #[command(subcommand)]
        command: CryptoCommand,
    },
    /// Manage project services.
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Discover and exercise local development API routes.
    Api {
        #[command(subcommand)]
        command: ApiCommand,
    },
    /// Generate framework-aware application resources.
    Resource {
        #[command(subcommand)]
        command: ResourceCommand,
    },
    /// Inspect and check configured databases.
    Db {
        #[command(subcommand)]
        command: DatabaseCommand,
    },
    /// Generate deployment artifacts.
    Deploy {
        #[command(subcommand)]
        command: DeployCommand,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ModuleCommand {
    /// Validate a strict versioned embedded-module metadata file.
    Validate {
        #[arg(long, default_value = "axvora-module.toml")]
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum DeployCommand {
    /// Generate an OCI Dockerfile for container deployment (no overwrite).
    Dockerfile {
        /// Output path for the generated Dockerfile.
        #[arg(long, default_value = "Dockerfile")]
        output: PathBuf,
        /// Cargo binary name to run (defaults to package name).
        #[arg(long)]
        bin: Option<String>,
        /// Runtime port exposed by the container.
        #[arg(long, default_value_t = 3000)]
        port: u16,
        /// Relative runtime asset to copy into the image (for example migrations); may be repeated.
        #[arg(long = "copy", value_name = "PATH", action = clap::ArgAction::Append)]
        copy_paths: Vec<PathBuf>,
    },
    /// Generate an OCI Dockerfile and optionally build the container image.
    Container {
        /// Output path for the generated Dockerfile.
        #[arg(long, default_value = "Dockerfile")]
        dockerfile: PathBuf,
        /// Cargo binary name to run (defaults to package name).
        #[arg(long)]
        bin: Option<String>,
        /// Runtime port exposed by the container.
        #[arg(long, default_value_t = 3000)]
        port: u16,
        /// Relative runtime asset to copy into the image (for example migrations); may be repeated.
        #[arg(long = "copy", value_name = "PATH", action = clap::ArgAction::Append)]
        copy_paths: Vec<PathBuf>,
        /// Image tag to build.
        #[arg(long, default_value = "axvora-app:latest")]
        tag: String,
        /// Build the image after validating and writing the Dockerfile.
        #[arg(long)]
        build: bool,
    },
    /// Generate a Docker Compose topology for the application and local services.
    Compose {
        /// Dependency service to include (postgres, mysql, redis, mailpit, rustfs); may be repeated.
        #[arg(long = "service", value_name = "SERVICE", action = clap::ArgAction::Append)]
        services: Vec<String>,
        /// Write the topology to a new file instead of stdout.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Dockerfile referenced by the application service.
        #[arg(long, default_value = "Dockerfile")]
        dockerfile: PathBuf,
        /// Runtime port published by the application service.
        #[arg(long, default_value_t = 3000)]
        port: u16,
    },
    /// Build the native release binary.
    Native {
        /// Select a workspace member by Cargo package name.
        #[arg(long)]
        package: Option<String>,
        /// Select the application binary when the package declares more than one.
        #[arg(long)]
        bin: Option<String>,
        /// Install the release binary at this new path.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Validate and describe the artifact without building.
        #[arg(long)]
        dry_run: bool,
        /// Print a machine-readable JSON manifest.
        #[arg(long)]
        json: bool,
    },
}

#[cfg(feature = "ai-config")]
#[derive(Debug, Subcommand)]
pub(super) enum AiCommand {
    /// Report effective AI configuration and diagnostics as JSON or text.
    Status {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum AddCommand {
    /// Configure authentication and authorization for the application.
    Auth {
        /// Reserved: JWT wiring is not implemented by this command.
        #[arg(long)]
        jwt: bool,
        /// Reserved: OIDC wiring is not implemented by this command.
        #[arg(long)]
        oidc: bool,
        /// Reserved: cookie-session wiring is not implemented by this command.
        #[arg(long)]
        session: bool,
        /// Reserved: CSRF wiring is not implemented by this command.
        #[arg(long)]
        csrf: bool,
        /// Remove the generated wiring and managed facade features instead.
        #[arg(long, conflicts_with_all = ["jwt", "oidc", "session", "csrf"])]
        remove: bool,
        /// Confirm that routes currently denied by generated auth may become public.
        #[arg(long, requires = "remove")]
        allow_public_routes: bool,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
    /// Configure a database and enable its facade feature.
    Database {
        #[arg(long, default_value = "local")]
        name: String,
        /// Database provider: sqlite, postgres, or mysql.
        #[arg(long)]
        provider: Option<String>,
        /// Database URL or ${ENV_VAR} reference.
        #[arg(long)]
        url: Option<String>,
        /// Attach the database to this service (defaults to the only enabled service).
        #[arg(long)]
        service: Option<String>,
        /// Explicitly adopt a matching pre-existing database configuration.
        #[arg(long)]
        adopt_existing: bool,
        /// Print a validated composition plan without changing files.
        #[arg(long)]
        dry_run: bool,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
    /// Configure structured logging through AXVORA Observability.
    Observability {
        /// Remove the generated logging initialization and features owned by AXVORA.
        #[arg(long)]
        remove: bool,
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum RemoveCommand {
    /// Remove a database configuration and service references without deleting data.
    Database {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
    /// Remove an AXVORA-owned provider integration after its instances are removed.
    DatabaseProvider {
        provider: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long, default_value = "Cargo.toml")]
        manifest: PathBuf,
    },
}

#[cfg(test)]
mod remove_command_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_database_removal_with_explicit_paths() -> Result<(), Box<dyn std::error::Error>> {
        let cli = Cli::try_parse_from([
            "axvora",
            "remove",
            "database",
            "local",
            "--file",
            "app.toml",
            "--manifest",
            "app/Cargo.toml",
        ])?;
        assert!(matches!(
            cli.command,
            Command::Remove {
                command: RemoveCommand::Database { name, file, manifest }
            } if name == "local"
                && file.as_path() == std::path::Path::new("app.toml")
                && manifest.as_path() == std::path::Path::new("app/Cargo.toml")
        ));
        Ok(())
    }

    #[test]
    fn parses_database_provider_removal_with_explicit_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let cli = Cli::try_parse_from([
            "axvora",
            "remove",
            "database-provider",
            "postgres",
            "--file",
            "app.toml",
            "--manifest",
            "app/Cargo.toml",
        ])?;
        assert!(matches!(
            cli.command,
            Command::Remove {
                command: RemoveCommand::DatabaseProvider { provider, file, manifest }
            } if provider == "postgres"
                && file.as_path() == std::path::Path::new("app.toml")
                && manifest.as_path() == std::path::Path::new("app/Cargo.toml")
        ));
        Ok(())
    }
}

#[cfg(test)]
mod add_command_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_explicit_database_adoption() -> Result<(), Box<dyn std::error::Error>> {
        let cli = Cli::try_parse_from([
            "axvora",
            "add",
            "database",
            "--name",
            "legacy",
            "--provider",
            "sqlite",
            "--url",
            "sqlite://legacy.db?mode=rwc",
            "--adopt-existing",
        ])?;
        assert!(matches!(
            cli.command,
            Command::Add {
                command: AddCommand::Database {
                    adopt_existing: true,
                    ..
                }
            }
        ));
        Ok(())
    }
}

#[cfg(test)]
mod auth_command_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn public_route_confirmation_requires_auth_removal() {
        assert!(Cli::try_parse_from(["axvora", "add", "auth", "--allow-public-routes"]).is_err());
        assert!(
            Cli::try_parse_from(["axvora", "add", "auth", "--remove", "--allow-public-routes"])
                .is_ok()
        );
    }
}

#[cfg(feature = "crypto-config")]
#[derive(Debug, Subcommand)]
pub(super) enum CryptoCommand {
    /// Validate the configured crypto policy and an optional inventory file.
    Status {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        profile: Option<String>,
        /// AXVORA crypto inventory JSON to validate.
        #[arg(long)]
        inventory: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ConfigCommand {
    /// Parse axvora.toml and validate its settings and environment references.
    Check {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        profile: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ServiceCommand {
    /// Create a service crate, manifest, and application registration.
    Scaffold { name: String },
    /// Preview or extract an independent HTTP service project.
    Extract {
        name: String,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, conflicts_with = "confirm")]
        dry_run: bool,
        /// Create the extracted project after reviewing the printed plan.
        #[arg(long)]
        confirm: bool,
    },
    /// List service manifests under services/.
    List,
    /// Render Docker Compose fragments for local development providers
    /// (postgres, mysql, redis, mailpit, rustfs). Prints to stdout unless
    /// --output names a new file. Secrets come from the environment.
    Compose {
        services: Vec<String>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Validate dependencies and print a dependency graph.
    Graph {
        #[arg(long, value_enum, default_value_t = GraphFormat::Mermaid)]
        format: GraphFormat,
    },
    /// Print one service manifest.
    Inspect { name: String },
    /// Disable a service while preserving its files and data.
    Disable {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Enable a service after validating the active service graph.
    Enable {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Archive a service without deleting its files or persistent data.
    Remove {
        name: String,
        /// Execute the reviewed removal plan. Without this flag, print the plan only.
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ResourceCommand {
    /// Generate a CRUD resource and run project tests.
    Scaffold {
        name: String,
        /// Persist through the selected configured SQLite database.
        #[arg(long)]
        database: Option<String>,
        /// Preview generated paths without writing files or invoking Cargo.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(super) enum ApiCommand {
    /// Discover routes declared in service manifests.
    Routes {
        #[arg(long)]
        json: bool,
    },
    /// Export discovered route contracts as an OpenAPI 3.1 document.
    Openapi {
        /// Write to a new file; omit to print JSON to stdout.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Write a typed fetch client for declared named-resource-v1 services.
    Sdk {
        #[arg(long)]
        output: PathBuf,
    },
    /// Send a bounded HTTP request to an IPv4 or IPv6 loopback development server.
    Request {
        #[arg(value_enum, ignore_case = true)]
        method: ApiMethod,
        url: String,
        /// Read JSON from a file instead of exposing it in process arguments.
        #[arg(long)]
        body_file: Option<PathBuf>,
        /// Explicitly save the raw request URL and body in the local private history.
        #[arg(long)]
        save_request: bool,
        /// Request bounded development diagnostics from the loopback host.
        #[arg(long)]
        debug: bool,
    },
    /// Show saved request metadata without response bodies or unredacted secrets.
    History,
    /// Inspect one request without printing saved URLs or bodies.
    Inspect {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Generate and compile-verify an in-process test from saved request metadata.
    TestDraft(TestDraftArgs),
    /// Replay an explicitly saved raw request, including any saved body.
    Replay {
        id: String,
        #[arg(long, required = true)]
        confirm: bool,
        /// Supply the target again when the original request was not explicitly saved.
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        body_file: Option<PathBuf>,
    },
    /// Print a shell-quoted cURL command for a saved request.
    Curl {
        id: String,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        body_file: Option<PathBuf>,
    },
}

mod api_types;
mod database_command;

pub(super) use api_types::{ApiMethod, GraphFormat, TestDraftArgs};
pub(super) use database_command::{DatabaseCommand, MigrationCommand};
