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
pub(super) enum DeployCommand {
    /// Generate a Dockerfile for container deployment (no overwrite).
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
