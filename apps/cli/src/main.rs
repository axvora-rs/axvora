use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
    str::FromStr,
};

use axvora_core::{RouteContract, ServiceDescriptor, ServiceId};
use axvora_db::{DatabaseConfig, DatabaseId, ProviderRegistry};
use axvora_host::validate_service_graph;
use clap::{Parser, Subcommand, ValueEnum};
use toml_edit::{DocumentMut, Item, Table, value};

mod extract;
mod project;

#[derive(Debug, Parser)]
#[command(
    name = "axvora",
    about = "Build, inspect, and manage AXVORA applications"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a standalone AXVORA application project.
    New {
        name: String,
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Check that the current directory contains a Cargo workspace.
    Doctor,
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
    /// Inspect and check configured databases.
    Db {
        #[command(subcommand)]
        command: DatabaseCommand,
    },
}

#[cfg(feature = "ai-config")]
#[derive(Debug, Subcommand)]
enum AiCommand {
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
enum ConfigCommand {
    /// Parse axvora.toml and validate its settings and environment references.
    Check {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        profile: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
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
enum DatabaseCommand {
    /// List configured database names and providers.
    List {
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Show non-secret settings for one configured database.
    Inspect {
        name: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Connect to configured database(s) and run a health check.
    Health {
        name: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
    },
    /// Apply pending migrations owned by one configured service.
    Migrate {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Create service-owned reversible SQL migration files.
    Migration {
        #[command(subcommand)]
        command: MigrationCommand,
    },
}

#[derive(Debug, Subcommand)]
enum MigrationCommand {
    /// Create a new migration file without applying it.
    Create {
        name: String,
        /// Create a forward-only migration instead of an up/down pair.
        #[arg(long)]
        simple: bool,
        #[arg(long)]
        service: String,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Show applied, pending, drifted, and missing migration files.
    Status {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Preview migrations that would be applied; does not change the database.
    Plan {
        #[arg(long)]
        service: String,
        #[arg(long)]
        database: Option<String>,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Preview a rollback by default; execute down migrations only with `--confirm`.
    Rollback {
        #[arg(long)]
        service: String,
        /// Keep this applied version and revert newer migrations; use 0 to revert all.
        #[arg(long)]
        to: i64,
        #[arg(long)]
        database: Option<String>,
        /// Execute the displayed rollback plan.
        #[arg(long)]
        confirm: bool,
        #[arg(long, default_value = "axvora.toml")]
        file: PathBuf,
        #[arg(long)]
        directory: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum GraphFormat {
    Mermaid,
    Json,
}

#[tokio::main]
async fn main() -> ExitCode {
    match execute(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn execute(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::New { name, directory } => {
            let framework_root = project::local_framework_root()?;
            let path = project::new_project(&directory, &framework_root, &name)?;
            println!("created AXVORA project `{name}` at {}", path.display());
            Ok(())
        }
        Command::Doctor => {
            if !PathBuf::from("Cargo.toml").is_file() {
                return Err("Cargo.toml was not found in the current directory".into());
            }
            println!("AXVORA workspace found");
            Ok(())
        }
        Command::Config { command } => match command {
            ConfigCommand::Check { file, profile } => {
                let config = load_application_config_for_profile(&file, profile.as_deref())?;
                println!(
                    "configuration valid: application={} environment={} services={} databases={} remote_services={}",
                    config.name,
                    config.environment,
                    config.services.len(),
                    config.databases.len(),
                    config.remote_services.len()
                );
                Ok(())
            }
        },
        #[cfg(feature = "ai-config")]
        Command::Ai { command } => match command {
            AiCommand::Status {
                file,
                profile,
                json,
            } => {
                let source = fs::read_to_string(&file)
                    .map_err(|error| format!("{}: {error}", file.display()))?;
                let settings = axvora_host::ApplicationConfig::parse_ai_for_profile(
                    &source,
                    profile.as_deref(),
                )
                .map_err(|error| format!("{}: {error}", file.display()))?;
                print_ai_status(&settings, json)
            }
        },
        Command::Service { command } => match command {
            ServiceCommand::Scaffold { name } => {
                let path = scaffold_service(Path::new("."), &name)?;
                println!("scaffolded service `{name}` at {}", path.display());
                Ok(())
            }
            ServiceCommand::Extract {
                name,
                output,
                dry_run: _,
                confirm,
            } => {
                let result = extract::extract_service(Path::new("."), &name, &output, confirm)?;
                println!("{result}");
                Ok(())
            }
            ServiceCommand::List => {
                let services = service_manifests()?;
                if services.is_empty() {
                    println!("No service manifests found under services/");
                } else {
                    for (_, descriptor) in services {
                        println!("{} {}", descriptor.id, descriptor.version);
                    }
                }
                Ok(())
            }
            ServiceCommand::Graph { format } => {
                let services = service_manifests()?;
                let descriptors = services
                    .iter()
                    .map(|(_, descriptor)| descriptor.clone())
                    .collect::<Vec<_>>();
                let order = validate_service_graph(&descriptors, &BTreeSet::new())
                    .map_err(|error| error.to_string())?;
                match format {
                    GraphFormat::Json => {
                        let graph = serde_json::json!({
                            "startup_order": order,
                            "services": descriptors,
                        });
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&graph)
                                .map_err(|error| error.to_string())?
                        );
                    }
                    GraphFormat::Mermaid => {
                        println!("flowchart TD");
                        println!(
                            "    %% startup order: {}",
                            order
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        for descriptor in &descriptors {
                            println!("    {}[\"{}\"]", descriptor.id, descriptor.id);
                        }
                        for descriptor in &descriptors {
                            for dependency in &descriptor.dependencies {
                                println!("    {} --> {}", dependency.service, descriptor.id);
                            }
                        }
                    }
                }
                Ok(())
            }
            ServiceCommand::Inspect { name } => {
                let (_, descriptor) = service_manifests()?
                    .into_iter()
                    .find(|(_, descriptor)| descriptor.id.as_str() == name)
                    .ok_or_else(|| format!("service `{name}` was not found under services/"))?;
                let content =
                    toml::to_string_pretty(&descriptor).map_err(|error| error.to_string())?;
                print!("{content}");
                Ok(())
            }
            ServiceCommand::Disable { name, file } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                set_service_enabled(&file, &name, false, &descriptors)?;
                println!("disabled service `{name}`; its files and data were preserved");
                Ok(())
            }
            ServiceCommand::Enable { name, file } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                set_service_enabled(&file, &name, true, &descriptors)?;
                println!("enabled service `{name}`");
                Ok(())
            }
            ServiceCommand::Remove { name, confirm } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                let result = remove_service(Path::new("."), &name, confirm, &descriptors)?;
                println!("{result}");
                Ok(())
            }
        },
        Command::Db { command } => execute_database(command).await,
    }
}

#[cfg(feature = "ai-config")]
fn print_ai_status(settings: &axvora_host::AiSettings, json: bool) -> Result<(), String> {
    let providers = settings
        .providers
        .iter()
        .map(|(id, provider)| {
            serde_json::json!({
                "id": id,
                "kind": provider.kind.as_str(),
                "enabled": provider.enabled,
                "local": provider.local,
                "region": provider.region,
                "endpoint_configured": provider.endpoint.is_some(),
                "credential_reference_configured": provider.credential_reference().is_some(),
            })
        })
        .collect::<Vec<_>>();
    let models = settings
        .models
        .iter()
        .map(|(id, model)| {
            serde_json::json!({
                "id": id,
                "provider": model.provider,
                "enabled": model.enabled,
                "capabilities": model.capabilities,
                "max_context_tokens": model.max_context_tokens,
                "max_output_tokens": model.max_output_tokens,
            })
        })
        .collect::<Vec<_>>();
    let transports = settings
        .mcp
        .transports
        .iter()
        .map(|transport| match transport {
            axvora_host::AiMcpTransport::Stdio => "stdio",
            axvora_host::AiMcpTransport::StreamableHttp => "streamable_http",
        })
        .collect::<Vec<_>>();
    let status = serde_json::json!({
        "ai_configuration_valid": true,
        "configured": settings.enabled,
        "enabled": settings.enabled,
        "runtime_activated": false,
        "providers": providers,
        "models": models,
        "routing": {
            "allowed_providers": settings.routing.allowed_providers,
            "allowed_regions": settings.routing.allowed_regions,
            "local_only": settings.routing.local_only,
            "effective_local_only": settings.effective_local_only(),
            "max_fallbacks": settings.routing.max_fallbacks,
        },
        "agents": {
            "enabled": settings.agents.enabled,
            "max_steps": settings.agents.max_steps,
            "max_tool_calls": settings.agents.max_tool_calls,
            "max_delegation_depth": settings.agents.max_delegation_depth,
            "timeout_seconds": settings.agents.timeout_seconds,
        },
        "mcp": {
            "enabled": settings.mcp.enabled,
            "transports": transports,
            "exposed_tools": settings.mcp.exposed_tools,
        },
        "retrieval": {
            "enabled": settings.retrieval.enabled,
            "provider": settings.retrieval.provider,
            "max_results": settings.retrieval.max_results,
            "max_document_bytes": settings.retrieval.max_document_bytes,
        },
        "memory": {
            "enabled": settings.memory.enabled,
            "provider": settings.memory.provider,
            "retention_seconds": settings.memory.retention_seconds,
            "allow_sensitive_storage": settings.memory.allow_sensitive_storage,
        },
        "privacy": {
            "local_only": settings.privacy.local_only,
            "allow_external_access": settings.privacy.allow_external_access,
            "log_prompts": settings.privacy.log_prompts,
        },
        "budgets": {
            "max_model_calls": settings.budgets.max_model_calls,
            "max_tool_calls": settings.budgets.max_tool_calls,
            "max_input_tokens": settings.budgets.max_input_tokens,
            "max_output_tokens": settings.budgets.max_output_tokens,
            "max_cost_microusd": settings.budgets.max_cost_microusd,
        },
        "diagnostics": {
            "ai_configuration_valid": true,
            "runtime_activation": "not_performed",
            "credential_values_loaded": false,
        },
    });
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&status).map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "AI enabled={} providers={} models={} effective_local_only={}",
            settings.enabled,
            settings.providers.len(),
            settings.models.len(),
            settings.effective_local_only(),
        );
        for (id, provider) in &settings.providers {
            println!(
                "provider {id} kind={} enabled={} local={}",
                provider.kind.as_str(),
                provider.enabled,
                provider.local,
            );
        }
        for (id, model) in &settings.models {
            println!(
                "model {id} provider={} enabled={} capabilities={}",
                model.provider,
                model.enabled,
                model.capabilities.join(","),
            );
        }
        println!("runtime providers were not activated; credential values were not loaded");
    }
    Ok(())
}

fn load_application_config(
    file: &std::path::Path,
) -> Result<axvora_host::ApplicationConfig, String> {
    load_application_config_for_profile(file, None)
}

fn load_application_config_for_profile(
    file: &std::path::Path,
    profile: Option<&str>,
) -> Result<axvora_host::ApplicationConfig, String> {
    let source =
        fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    axvora_host::ApplicationConfig::parse_for_profile(&source, profile)
        .map_err(|error| format!("{}: {error}", file.display()))
}

async fn execute_database(command: DatabaseCommand) -> Result<(), String> {
    match command {
        DatabaseCommand::List { file } => {
            let config = load_application_config(&file)?;
            if config.databases.is_empty() {
                println!("No databases configured");
            }
            for database in config.databases {
                println!(
                    "{} {}",
                    database.id,
                    database.provider_id().unwrap_or("unknown")
                );
            }
            Ok(())
        }
        DatabaseCommand::Inspect { name, file } => {
            let config = load_application_config(&file)?;
            let database = find_database(config.databases, &name)?;
            for line in database_inspection(&database) {
                println!("{line}");
            }
            Ok(())
        }
        DatabaseCommand::Health { name, file } => {
            let config = load_application_config(&file)?;
            let databases = match name {
                Some(name) => vec![find_database(config.databases, &name)?],
                None => config.databases,
            };
            if databases.is_empty() {
                println!("No databases configured");
                return Ok(());
            }

            let registry = provider_registry()?;
            for database in databases {
                let provider_id = database.provider_id().map_err(|error| error.to_string())?;
                if !registry.provider_ids().any(|id| id == provider_id) {
                    return Err(format!(
                        "database `{}` uses provider `{provider_id}`, which is not enabled in this CLI build",
                        database.id
                    ));
                }
                let engine = registry
                    .connect(&database)
                    .await
                    .map_err(|error| format!("database `{}`: {error}", database.id))?;
                let health = engine.health_check().await;
                engine.shutdown().await;
                health.map_err(|error| {
                    format!("database `{}` health check failed: {error}", database.id)
                })?;
                println!("{} healthy", database.id);
            }
            Ok(())
        }
        DatabaseCommand::Migrate {
            service,
            database,
            file,
            directory,
        } => {
            let config = load_application_config(&file)?;
            let service_settings = config.services.get(&service).ok_or_else(|| {
                format!("service `{service}` is not configured in the application")
            })?;
            if !service_settings.enabled {
                return Err(format!(
                    "service `{service}` is disabled in the application"
                ));
            }
            let database_names = match database {
                Some(database) if service_settings.databases.contains(&database) => vec![database],
                Some(database) => {
                    return Err(format!(
                        "service `{service}` does not declare database `{database}`"
                    ));
                }
                None if service_settings.databases.len() == 1 => service_settings.databases.clone(),
                None if service_settings.databases.is_empty() => {
                    return Err(format!("service `{service}` declares no databases"));
                }
                None => {
                    return Err(format!(
                        "service `{service}` declares multiple databases; select one with `--database`"
                    ));
                }
            };
            let source = directory
                .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
            if !source.is_dir() {
                return Err(format!(
                    "migration directory `{}` was not found",
                    source.display()
                ));
            }
            let registry = provider_registry()?;
            for name in database_names {
                let db = find_database(config.databases.clone(), &name)?;
                let engine = registry
                    .connect(&db)
                    .await
                    .map_err(|error| format!("database `{name}`: {error}"))?;
                let result = run_database_migrations(engine.as_ref(), &source).await;
                engine.shutdown().await;
                result?;
                println!("service `{service}` migrations applied to `{name}`");
            }
            Ok(())
        }
        DatabaseCommand::Migration { command } => match command {
            MigrationCommand::Create {
                name,
                simple,
                service,
                file,
                directory,
            } => {
                let config = load_application_config(&file)?;
                let service_settings = config.services.get(&service).ok_or_else(|| {
                    format!("service `{service}` is not configured in the application")
                })?;
                if !service_settings.enabled {
                    return Err(format!(
                        "service `{service}` is disabled in the application"
                    ));
                }
                let directory = directory
                    .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
                let paths = create_migration_files(&name, &directory, !simple)?;
                for path in paths {
                    println!("created migration {}", path.display());
                }
                Ok(())
            }
            MigrationCommand::Status {
                service,
                database,
                file,
                directory,
            } => execute_migration_view(service, database, file, directory, false).await,
            MigrationCommand::Plan {
                service,
                database,
                file,
                directory,
            } => execute_migration_view(service, database, file, directory, true).await,
            MigrationCommand::Rollback {
                service,
                to,
                database,
                confirm,
                file,
                directory,
            } => execute_migration_rollback(service, database, to, confirm, file, directory).await,
        },
    }
}

async fn execute_migration_view(
    service: String,
    database: Option<String>,
    file: PathBuf,
    directory: Option<PathBuf>,
    plan: bool,
) -> Result<(), String> {
    #[cfg(not(feature = "migrations"))]
    {
        let _ = (service, database, file, directory, plan);
        Err("migration status and planning require the CLI `migrations` feature".into())
    }
    #[cfg(feature = "migrations")]
    {
        let config = load_application_config(&file)?;
        let service_settings = config
            .services
            .get(&service)
            .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
        if !service_settings.enabled {
            return Err(format!(
                "service `{service}` is disabled in the application"
            ));
        }
        let names = select_service_databases(service_settings, &service, database)?;
        let source = directory
            .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
        if !source.is_dir() {
            return Err(format!(
                "migration directory `{}` was not found",
                source.display()
            ));
        }
        let registry = provider_registry()?;
        for name in names {
            let db = find_database(config.databases.clone(), &name)?;
            let engine = registry
                .connect(&db)
                .await
                .map_err(|error| format!("database `{name}`: {error}"))?;
            let result = database_migration_status(engine.as_ref(), &source).await;
            engine.shutdown().await;
            let statuses = result?;
            if plan {
                let mut pending = false;
                let mut blocked = false;
                for status in statuses {
                    match status.state {
                        axvora_db::MigrationState::Pending => {
                            pending = true;
                            println!("apply {} {}", status.version, status.description);
                        }
                        axvora_db::MigrationState::ChecksumMismatch => {
                            blocked = true;
                            println!(
                                "ERROR checksum mismatch {} {}",
                                status.version, status.description
                            );
                        }
                        axvora_db::MigrationState::MissingLocalFile => {
                            blocked = true;
                            println!("ERROR missing local migration {}", status.version);
                        }
                        axvora_db::MigrationState::Applied => {}
                    }
                }
                if blocked {
                    return Err("migration plan found schema history drift".into());
                }
                if !pending {
                    println!("database `{name}` is up to date");
                }
            } else {
                for status in statuses {
                    println!(
                        "{} {:?} reversible={} {}",
                        status.version, status.state, status.reversible, status.description
                    );
                }
            }
        }
        Ok(())
    }
}

async fn execute_migration_rollback(
    service: String,
    database: Option<String>,
    target: i64,
    confirm: bool,
    file: PathBuf,
    directory: Option<PathBuf>,
) -> Result<(), String> {
    #[cfg(not(feature = "migrations"))]
    {
        let _ = (service, database, target, confirm, file, directory);
        Err("migration rollback requires the CLI `migrations` feature".into())
    }
    #[cfg(feature = "migrations")]
    {
        let config = load_application_config(&file)?;
        let service_settings = config
            .services
            .get(&service)
            .ok_or_else(|| format!("service `{service}` is not configured in the application"))?;
        if !service_settings.enabled {
            return Err(format!(
                "service `{service}` is disabled in the application"
            ));
        }
        let names = select_service_databases(service_settings, &service, database)?;
        let source = directory
            .unwrap_or_else(|| PathBuf::from("services").join(&service).join("migrations"));
        if !source.is_dir() {
            return Err(format!(
                "migration directory `{}` was not found",
                source.display()
            ));
        }
        let registry = provider_registry()?;
        for name in names {
            let db = find_database(config.databases.clone(), &name)?;
            let engine = registry
                .connect(&db)
                .await
                .map_err(|error| format!("database `{name}`: {error}"))?;
            let result: Result<(), String> = async {
                let statuses = database_migration_status(engine.as_ref(), &source).await?;
                let rollback = plan_migration_rollback(&statuses, target)?;
                println!("database `{name}` rollback plan to {target}:");
                for migration in &rollback {
                    println!("revert {} {}", migration.version, migration.description);
                }
                if rollback.is_empty() {
                    println!("database `{name}` is already at or below version {target}");
                    return Ok(());
                }
                if !confirm {
                    println!("plan only; pass `--confirm` to execute these down migrations");
                    return Ok(());
                }

                database_migration_rollback(engine.as_ref(), &source, target).await?;
                let after = database_migration_status(engine.as_ref(), &source).await?;
                if after.iter().any(|migration| {
                    migration.state == axvora_db::MigrationState::Applied
                        && migration.version > target
                }) || (target != 0
                    && !after.iter().any(|migration| {
                        migration.version == target
                            && migration.state == axvora_db::MigrationState::Applied
                    }))
                {
                    return Err("migration rollback did not reach the requested version".into());
                }
                println!("database `{name}` rolled back to version {target}");
                Ok(())
            }
            .await;
            engine.shutdown().await;
            result?;
        }
        Ok(())
    }
}

#[cfg(feature = "migrations")]
fn plan_migration_rollback(
    statuses: &[axvora_db::MigrationStatus],
    target: i64,
) -> Result<Vec<axvora_db::MigrationStatus>, String> {
    if target < 0 {
        return Err("rollback target must be zero or an applied migration version".into());
    }
    if let Some(status) = statuses.iter().find(|status| {
        matches!(
            status.state,
            axvora_db::MigrationState::ChecksumMismatch
                | axvora_db::MigrationState::MissingLocalFile
        )
    }) {
        return Err(format!(
            "rollback blocked by migration history drift at version {}",
            status.version
        ));
    }
    let applied = statuses
        .iter()
        .filter(|status| status.state == axvora_db::MigrationState::Applied)
        .collect::<Vec<_>>();
    if target == 0 && applied.iter().any(|status| status.version <= 0) {
        return Err("rollback target 0 is reserved; migration versions must be positive".into());
    }
    if target != 0 && !applied.iter().any(|status| status.version == target) {
        return Err(format!(
            "rollback target {target} is not an applied migration version"
        ));
    }
    let mut rollback = applied
        .into_iter()
        .filter(|status| status.version > target)
        .cloned()
        .collect::<Vec<_>>();
    if let Some(status) = rollback.iter().find(|status| !status.reversible) {
        return Err(format!(
            "rollback blocked: migration {} has no down migration",
            status.version
        ));
    }
    rollback.sort_unstable_by_key(|migration| std::cmp::Reverse(migration.version));
    Ok(rollback)
}

#[cfg(feature = "migrations")]
fn select_service_databases(
    service_settings: &axvora_host::ServiceSettings,
    service: &str,
    selected: Option<String>,
) -> Result<Vec<String>, String> {
    match selected {
        Some(database) if service_settings.databases.contains(&database) => Ok(vec![database]),
        Some(database) => Err(format!(
            "service `{service}` does not declare database `{database}`"
        )),
        None if service_settings.databases.len() == 1 => Ok(service_settings.databases.clone()),
        None if service_settings.databases.is_empty() => {
            Err(format!("service `{service}` declares no databases"))
        }
        None => Err(format!(
            "service `{service}` declares multiple databases; select one with `--database`"
        )),
    }
}

#[cfg(feature = "migrations")]
async fn database_migration_status(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
) -> Result<Vec<axvora_db::MigrationStatus>, String> {
    #[cfg(feature = "sqlite")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "postgres")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "mysql")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::migration_status(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}

#[cfg(feature = "migrations")]
async fn database_migration_rollback(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
    target: i64,
) -> Result<(), String> {
    #[cfg(feature = "sqlite")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "postgres")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "mysql")]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::rollback_migrations(database.pool(), source, target)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}

fn create_migration_files(
    name: &str,
    directory: &std::path::Path,
    reversible: bool,
) -> Result<Vec<PathBuf>, String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        || !name.as_bytes()[0].is_ascii_lowercase()
    {
        return Err("migration name must start with a lowercase letter and contain only lowercase letters, digits, or underscores".into());
    }
    let version = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is earlier than the Unix epoch".to_owned())?
        .as_nanos();
    fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let up_path = directory.join(if reversible {
        format!("{version}_{name}.up.sql")
    } else {
        format!("{version}_{name}.sql")
    });
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&up_path)
        .map_err(|error| format!("{}: {error}", up_path.display()))?;
    drop(file);

    if !reversible {
        return Ok(vec![up_path]);
    }

    let down_path = directory.join(format!("{version}_{name}.down.sql"));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&down_path)
    {
        Ok(file) => {
            drop(file);
            Ok(vec![up_path, down_path])
        }
        Err(error) => {
            let cleanup = std::fs::remove_file(&up_path);
            let cleanup_note = cleanup
                .err()
                .map(|cleanup_error| {
                    format!("; could not remove {}: {cleanup_error}", up_path.display())
                })
                .unwrap_or_default();
            Err(format!("{}: {error}{cleanup_note}", down_path.display()))
        }
    }
}

#[allow(unused_variables)]
async fn run_database_migrations(
    engine: &dyn axvora_db::DatabaseEngine,
    source: &std::path::Path,
) -> Result<(), String> {
    #[cfg(all(feature = "sqlite", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::sqlite::SqliteDatabase>()
    {
        return axvora_db::sqlite::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(all(feature = "postgres", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::postgres::PostgresDatabase>()
    {
        return axvora_db::postgres::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(all(feature = "mysql", feature = "migrations"))]
    if let Some(database) = engine
        .native_handle()
        .downcast_ref::<axvora_db::mysql::MySqlDatabase>()
    {
        return axvora_db::mysql::run_migrations(database.pool(), source)
            .await
            .map_err(|error| error.to_string());
    }
    Err(format!(
        "provider `{}` does not have migration support enabled in this CLI build",
        engine.provider_id()
    ))
}

fn database_inspection(database: &DatabaseConfig) -> [String; 5] {
    [
        format!("name: {}", database.id),
        format!("provider: {}", database.provider_id().unwrap_or("unknown")),
        format!("max_connections: {}", database.max_connections),
        format!(
            "acquire_timeout_seconds: {}",
            database.acquire_timeout_seconds
        ),
        format!("tls_mode: {:?}", database.tls_mode),
    ]
}

fn find_database(databases: Vec<DatabaseConfig>, name: &str) -> Result<DatabaseConfig, String> {
    let id =
        DatabaseId::new(name.to_owned()).map_err(|_| format!("invalid database name `{name}`"))?;
    databases
        .into_iter()
        .find(|database| database.id == id)
        .ok_or_else(|| format!("database `{name}` was not found in application configuration"))
}

fn provider_registry() -> Result<ProviderRegistry, String> {
    #[allow(unused_mut)]
    let mut registry = ProviderRegistry::new();
    #[cfg(feature = "sqlite")]
    registry
        .register(axvora_db::sqlite::SqliteProvider)
        .map_err(|error| error.to_string())?;
    #[cfg(feature = "postgres")]
    registry
        .register(axvora_db::postgres::PostgresProvider)
        .map_err(|error| error.to_string())?;
    #[cfg(feature = "mysql")]
    registry
        .register(axvora_db::mysql::MySqlProvider)
        .map_err(|error| error.to_string())?;
    Ok(registry)
}

fn service_manifests() -> Result<Vec<(PathBuf, ServiceDescriptor)>, String> {
    let root = PathBuf::from("services");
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

fn set_service_enabled(
    file: &Path,
    name: &str,
    enabled: bool,
    descriptors: &[ServiceDescriptor],
) -> Result<(), String> {
    let target = descriptors
        .iter()
        .find(|descriptor| descriptor.id.as_str() == name)
        .ok_or_else(|| format!("service `{name}` has no service manifest"))?;
    let source =
        fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let mut document =
        DocumentMut::from_str(&source).map_err(|error| format!("{}: {error}", file.display()))?;
    let known_services = descriptors
        .iter()
        .map(|descriptor| descriptor.id.as_str())
        .collect::<BTreeSet<_>>();
    if let Some(configured_services) = document.get("services") {
        let configured_services = configured_services
            .as_table_like()
            .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
        if let Some((unknown, _)) = configured_services
            .iter()
            .find(|(service, _)| !known_services.contains(*service))
        {
            return Err(format!(
                "axvora.toml configures service `{unknown}` without a service manifest"
            ));
        }
    }
    let mut active = Vec::with_capacity(descriptors.len());
    for descriptor in descriptors {
        let current_enabled = configured_service_enabled(&document, descriptor.id.as_str())?;
        let is_enabled = if descriptor.id == target.id {
            enabled
        } else {
            current_enabled
        };
        if is_enabled {
            active.push(descriptor.clone());
        }
    }
    let active_ids = active
        .iter()
        .map(|descriptor| descriptor.id.clone())
        .collect::<BTreeSet<_>>();
    for descriptor in &active {
        for dependency in &descriptor.dependencies {
            if !dependency.optional && !active_ids.contains(&dependency.service) {
                return Err(format!(
                    "cannot update service `{name}`: enabled service `{}` requires service `{}`",
                    descriptor.id, dependency.service
                ));
            }
        }
    }
    validate_service_graph(&active, &BTreeSet::new())
        .map_err(|error| format!("active service graph would be invalid: {error}"))?;

    if !document.as_table().contains_key("services") {
        document
            .as_table_mut()
            .insert("services", Item::Table(Table::new()));
    }
    let services = document
        .get_mut("services")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
    if !services.contains_key(name) {
        services.insert(name, Item::Table(Table::new()));
    }
    let settings = services
        .get_mut(name)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| format!("axvora.toml [services.{name}] must be a table"))?;
    settings.insert("enabled", value(enabled));

    atomic_write(file, &document.to_string())
        .map_err(|error| format!("{}: {error}", file.display()))
}

fn configured_service_enabled(document: &DocumentMut, name: &str) -> Result<bool, String> {
    let Some(services) = document.get("services") else {
        return Ok(true);
    };
    let services = services
        .as_table_like()
        .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
    let Some(settings) = services.get(name) else {
        return Ok(true);
    };
    let settings = settings
        .as_table_like()
        .ok_or_else(|| format!("axvora.toml [services.{name}] must be a table"))?;
    match settings.get("enabled") {
        None => Ok(true),
        Some(enabled) => enabled
            .as_bool()
            .ok_or_else(|| format!("axvora.toml services.{name}.enabled must be a boolean")),
    }
}

fn remove_service(
    root: &Path,
    name: &str,
    confirm: bool,
    descriptors: &[ServiceDescriptor],
) -> Result<String, String> {
    validate_service_name(name)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let target = descriptors
        .iter()
        .find(|descriptor| descriptor.id.as_str() == name)
        .ok_or_else(|| format!("service `{name}` has no service manifest"))?;
    let service_root = root.join("services");
    let service_dir = service_root.join(name);
    let service_metadata = fs::symlink_metadata(&service_root)
        .map_err(|error| format!("{}: {error}", service_root.display()))?;
    if service_metadata.file_type().is_symlink() || !service_metadata.is_dir() {
        return Err(format!(
            "refusing unsafe services directory: {}",
            service_root.display()
        ));
    }
    let service_metadata = fs::symlink_metadata(&service_dir)
        .map_err(|error| format!("{}: {error}", service_dir.display()))?;
    if service_metadata.file_type().is_symlink() || !service_metadata.is_dir() {
        return Err(format!(
            "refusing unsafe service path: {}",
            service_dir.display()
        ));
    }
    let service_manifest = service_dir.join("service.toml");
    ensure_regular_file(&service_manifest)?;
    let manifest_source = fs::read_to_string(&service_manifest)
        .map_err(|error| format!("{}: {error}", service_manifest.display()))?;
    let manifest: ServiceDescriptor = toml::from_str(&manifest_source)
        .map_err(|error| format!("{}: {error}", service_manifest.display()))?;
    if manifest.id != target.id {
        return Err(format!(
            "service manifest identifier `{}` does not match directory `{name}`",
            manifest.id
        ));
    }

    let cargo_path = root.join("Cargo.toml");
    ensure_regular_file(&cargo_path)?;
    let cargo_source = fs::read_to_string(&cargo_path)
        .map_err(|error| format!("{}: {error}", cargo_path.display()))?;
    let updated_cargo = remove_workspace_member(&cargo_source, &format!("services/{name}"))?;
    let config_path = root.join("axvora.toml");
    ensure_regular_file(&config_path)?;
    let config_source = fs::read_to_string(&config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let mut config = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;

    let known_services = descriptors
        .iter()
        .map(|descriptor| descriptor.id.as_str())
        .collect::<BTreeSet<_>>();
    if let Some(configured_services) = config.get("services") {
        let configured_services = configured_services
            .as_table_like()
            .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
        if let Some((unknown, _)) = configured_services
            .iter()
            .find(|(service, _)| !known_services.contains(*service))
        {
            return Err(format!(
                "axvora.toml configures service `{unknown}` without a service manifest"
            ));
        }
    }
    let mut active = Vec::new();
    for descriptor in descriptors {
        if descriptor.id == target.id {
            continue;
        }
        if configured_service_enabled(&config, descriptor.id.as_str())? {
            active.push(descriptor.clone());
        }
    }
    validate_service_graph(&active, &BTreeSet::new()).map_err(|error| {
        format!(
            "cannot remove service `{name}`: remaining active service graph is invalid: {error}"
        )
    })?;

    if let Some(services) = config.get_mut("services").and_then(Item::as_table_like_mut) {
        services.remove(name);
    }
    let updated_config = config.to_string();
    let archive_root = root.join(".axvora-removed-services");
    match fs::symlink_metadata(&archive_root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(format!(
                "refusing unsafe archive path: {}",
                archive_root.display()
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", archive_root.display())),
    }
    let archive_dir = archive_root.join(name);
    match fs::symlink_metadata(&archive_dir) {
        Ok(_) => {
            return Err(format!(
                "service archive already exists: {}",
                archive_dir.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", archive_dir.display())),
    }
    let plan = format!(
        "removal plan for `{name}`: move {} to {}; remove its explicit Cargo workspace entry and application activation entry; keep database settings and archived files. Re-run with `--confirm` to execute",
        service_dir.display(),
        archive_dir.display()
    );
    if !confirm {
        return Ok(plan);
    }

    if !archive_root.exists() {
        fs::create_dir(&archive_root)
            .map_err(|error| format!("{}: {error}", archive_root.display()))?;
    }
    fs::rename(&service_dir, &archive_dir)
        .map_err(|error| format!("{}: {error}", service_dir.display()))?;
    if let Err(error) = atomic_write(&cargo_path, &updated_cargo) {
        let rollback = fs::rename(&archive_dir, &service_dir);
        if rollback.is_err() {
            return Err(format!(
                "{}: {error}; service archive rollback also failed",
                cargo_path.display()
            ));
        }
        return Err(format!("{}: {error}", cargo_path.display()));
    }
    if let Err(error) = atomic_write(&config_path, &updated_config) {
        let cargo_rollback = atomic_write(&cargo_path, &cargo_source);
        let service_rollback = fs::rename(&archive_dir, &service_dir);
        if cargo_rollback.is_err() || service_rollback.is_err() {
            return Err(format!(
                "{}: {error}; workspace or service archive rollback also failed",
                config_path.display()
            ));
        }
        return Err(format!("{}: {error}", config_path.display()));
    }
    Ok(format!(
        "removed service `{name}` from the active workspace and archived its files at {}",
        archive_dir.display()
    ))
}

fn remove_workspace_member(source: &str, member: &str) -> Result<String, String> {
    let mut document =
        DocumentMut::from_str(source).map_err(|error| format!("invalid Cargo.toml: {error}"))?;
    let workspace = document
        .get_mut("workspace")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml has no [workspace] table".to_owned())?;
    let members = workspace
        .get_mut("members")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| "Cargo.toml workspace.members must be an array".to_owned())?;
    let indexes = members
        .iter()
        .enumerate()
        .filter_map(|(index, item)| (item.as_str() == Some(member)).then_some(index))
        .collect::<Vec<_>>();
    for index in indexes.into_iter().rev() {
        members.remove(index);
    }
    Ok(document.to_string())
}

fn ensure_regular_file(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("refusing unsafe file path: {}", path.display()));
    }
    Ok(())
}

fn scaffold_service(root: &Path, name: &str) -> Result<PathBuf, String> {
    validate_service_name(name)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let service_id = ServiceId::new(name.to_owned()).map_err(|error| error.to_string())?;
    let cargo_manifest = root.join("Cargo.toml");
    let cargo_source = fs::read_to_string(&cargo_manifest)
        .map_err(|error| format!("{}: {error}", cargo_manifest.display()))?;
    let updated_cargo = add_workspace_member(&cargo_source, &format!("services/{name}"))?;

    let application_config = root.join("axvora.toml");
    let existing_config = match fs::read_to_string(&application_config) {
        Ok(contents) => Some(contents),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", application_config.display())),
    };
    let updated_config = register_service(existing_config.as_deref(), name)?;

    let service_root = root.join("services");
    match fs::symlink_metadata(&service_root) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(format!(
                "refusing symlinked service directory: {}",
                service_root.display()
            ));
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(format!(
                "service path is not a directory: {}",
                service_root.display()
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&service_root)
                .map_err(|error| format!("{}: {error}", service_root.display()))?;
        }
        Err(error) => return Err(format!("{}: {error}", service_root.display())),
    }
    let service_dir = service_root.join(name);
    if service_dir.exists() {
        return Err(format!(
            "service path already exists: {}",
            service_dir.display()
        ));
    }

    let struct_name = service_struct_name(name);
    let package_name = format!("axvora-service-{name}");
    let mut descriptor = ServiceDescriptor::new(service_id, "0.1.0");
    descriptor.routes.push(RouteContract {
        method: "GET".to_owned(),
        path: format!("/{name}"),
    });
    let service_manifest =
        toml::to_string_pretty(&descriptor).map_err(|error| error.to_string())?;
    let package_manifest = format!(
        "[package]\nname = \"{package_name}\"\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\nrust-version.workspace = true\n\n[dependencies]\nasync-trait.workspace = true\naxvora = {{ path = \"../../crates/axvora\" }}\n\n[lints]\nworkspace = true\n"
    );
    let source = format!(
        "use axvora::{{axum::{{Router, routing::get}}, HttpService, RouteContract, Service, ServiceDescriptor, ServiceId}};\n\n#[derive(Default)]\npub struct {struct_name};\n\n#[async_trait::async_trait]\nimpl Service for {struct_name} {{\n    fn descriptor(&self) -> ServiceDescriptor {{\n        let id = ServiceId::new(\"{name}\")\n            .unwrap_or_else(|error| panic!(\"generated service id is valid: {{error}}\"));\n        let mut descriptor = ServiceDescriptor::new(id, env!(\"CARGO_PKG_VERSION\"));\n        descriptor.routes.push(RouteContract {{\n            method: \"GET\".to_owned(),\n            path: \"/{name}\".to_owned(),\n        }});\n        descriptor\n    }}\n}}\n\nimpl HttpService for {struct_name} {{\n    fn router(&self) -> Router {{\n        Router::new().route(\"/{name}\", get(|| async {{ \"{name} service\" }}))\n    }}\n}}\n"
    );

    fs::create_dir(&service_dir).map_err(|error| format!("{}: {error}", service_dir.display()))?;
    let generation = (|| {
        write_new_file(&service_dir.join("Cargo.toml"), &package_manifest)?;
        write_new_file(&service_dir.join("service.toml"), &service_manifest)?;
        let source_dir = service_dir.join("src");
        fs::create_dir(&source_dir).map_err(|error| error.to_string())?;
        write_new_file(&source_dir.join("lib.rs"), &source)?;
        Ok::<(), String>(())
    })();
    if let Err(error) = generation {
        let _ = fs::remove_dir_all(&service_dir);
        return Err(format!("failed to generate service files: {error}"));
    }

    if let Err(error) = atomic_write(&cargo_manifest, &updated_cargo) {
        let _ = fs::remove_dir_all(&service_dir);
        return Err(format!("{}: {error}", cargo_manifest.display()));
    }
    if let Err(error) = atomic_write(&application_config, &updated_config) {
        let rollback = atomic_write(&cargo_manifest, &cargo_source);
        let cleanup = fs::remove_dir_all(&service_dir);
        if rollback.is_err() || cleanup.is_err() {
            return Err(format!(
                "{}: {error}; rollback or generated-file cleanup also failed",
                application_config.display()
            ));
        }
        return Err(format!("{}: {error}", application_config.display()));
    }
    Ok(service_dir)
}

fn validate_service_name(name: &str) -> Result<(), String> {
    let mut bytes = name.bytes();
    if !matches!(bytes.next(), Some(b'a'..=b'z'))
        || !bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(
            "service scaffold names must start with a lowercase ASCII letter and contain only lowercase letters, digits, or hyphens".to_owned(),
        );
    }
    ServiceId::new(name.to_owned()).map_err(|error| error.to_string())?;
    Ok(())
}

fn service_struct_name(name: &str) -> String {
    let mut result = String::new();
    for segment in name.split('-') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            result.push(first.to_ascii_uppercase());
            result.extend(chars);
        }
    }
    format!("{result}Service")
}

fn add_workspace_member(source: &str, member: &str) -> Result<String, String> {
    let mut document =
        DocumentMut::from_str(source).map_err(|error| format!("invalid Cargo.toml: {error}"))?;
    let workspace = document
        .get_mut("workspace")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml has no [workspace] table".to_owned())?;
    let members = workspace
        .get_mut("members")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| "Cargo.toml workspace.members must be an array".to_owned())?;
    if members.iter().any(|value| value.as_str() == Some(member)) {
        return Err(format!("workspace member `{member}` is already registered"));
    }
    if members
        .iter()
        .any(|value| matches!(value.as_str(), Some("services/*" | "services/**")))
    {
        return Ok(document.to_string());
    }
    members.push(member);
    Ok(document.to_string())
}

fn register_service(source: Option<&str>, name: &str) -> Result<String, String> {
    let mut document = match source {
        Some(source) => DocumentMut::from_str(source)
            .map_err(|error| format!("invalid axvora.toml: {error}"))?,
        None => DocumentMut::new(),
    };
    let root = document.as_table_mut();
    if !root.contains_key("application") {
        let mut application = Table::new();
        application.insert("name", value("axvora"));
        application.insert("environment", value("development"));
        root.insert("application", Item::Table(application));
    }
    let application = root
        .get_mut("application")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "axvora.toml [application] must be a table".to_owned())?;
    for (key, default) in [("name", "axvora"), ("environment", "development")] {
        if let Some(item) = application.get(key) {
            if item.as_str().is_none() {
                return Err(format!("axvora.toml application.{key} must be a string"));
            }
        } else {
            application.insert(key, value(default));
        }
    }
    if !root.contains_key("services") {
        root.insert("services", Item::Table(Table::new()));
    }
    let services = root
        .get_mut("services")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "axvora.toml [services] must be a table".to_owned())?;
    if services.contains_key(name) {
        return Err(format!(
            "service `{name}` is already configured in axvora.toml"
        ));
    }
    let mut settings = Table::new();
    settings.insert("enabled", value(true));
    services.insert(name, Item::Table(settings));
    Ok(document.to_string())
}

fn write_new_file(path: &Path, content: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.write_all(content.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn atomic_write(path: &Path, content: &str) -> std::io::Result<()> {
    let existing_permissions = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(std::io::Error::other(format!(
                "refusing unsafe file path: {}",
                path.display()
            )));
        }
        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| std::io::Error::other("path has no valid file name"))?;
    let temporary = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        if let Some(permissions) = existing_permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        Cli, add_workspace_member, create_migration_files, database_inspection, remove_service,
        scaffold_service, set_service_enabled,
    };
    use axvora_core::{ServiceDescriptor, ServiceId};
    use axvora_db::{DatabaseConfig, DatabaseId};
    use clap::Parser;
    use std::fs;

    #[test]
    fn service_scaffold_creates_crate_and_preserves_application_config() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = []\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        fs::write(
            root.join("axvora.toml"),
            "# keep this comment\n[application]\nname = \"shop\"\nenvironment = \"test\"\n\n[databases.users]\nurl = \"sqlite::memory:\"\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));

        let service = scaffold_service(root, "user-accounts")
            .unwrap_or_else(|error| panic!("scaffold should succeed: {error}"));
        assert!(service.join("Cargo.toml").is_file());
        assert!(service.join("service.toml").is_file());
        assert!(service.join("src/lib.rs").is_file());

        let workspace: toml::Value =
            toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default())
                .unwrap_or_else(|error| panic!("valid workspace TOML: {error}"));
        assert_eq!(
            workspace["workspace"]["members"][0].as_str(),
            Some("services/user-accounts")
        );

        let config_source = fs::read_to_string(root.join("axvora.toml")).unwrap_or_default();
        assert!(config_source.contains("# keep this comment"));
        let config: toml::Value = toml::from_str(&config_source)
            .unwrap_or_else(|error| panic!("valid application TOML: {error}"));
        assert_eq!(config["application"]["name"].as_str(), Some("shop"));
        assert_eq!(
            config["services"]["user-accounts"]["enabled"].as_bool(),
            Some(true)
        );
        assert_eq!(
            config["databases"]["users"]["url"].as_str(),
            Some("sqlite::memory:")
        );
    }

    #[test]
    fn service_scaffold_refuses_invalid_or_existing_targets_without_overwriting() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = []\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        assert!(scaffold_service(root, "../escape").is_err());
        assert!(!root.join("services").exists());

        scaffold_service(root, "accounts").unwrap_or_else(|error| panic!("{error}"));
        let existing_source =
            fs::read_to_string(root.join("services/accounts/src/lib.rs")).unwrap_or_default();
        assert!(scaffold_service(root, "accounts").is_err());
        assert_eq!(
            fs::read_to_string(root.join("services/accounts/src/lib.rs")).unwrap_or_default(),
            existing_source
        );
    }

    #[test]
    fn service_scaffold_validates_configs_before_creating_files() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        let cargo = "[workspace]\nresolver = \"2\"\nmembers = []\n";
        fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
        fs::write(root.join("axvora.toml"), "application = false\n")
            .unwrap_or_else(|error| panic!("{error}"));

        assert!(scaffold_service(root, "accounts").is_err());
        assert_eq!(
            fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
            cargo
        );
        assert!(!root.join("services").exists());
    }

    #[test]
    fn service_scaffold_preserves_preexisting_temporary_files() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        let cargo = "[workspace]\nresolver = \"2\"\nmembers = []\n";
        fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
        let temporary = root.join(format!(".Cargo.toml.{}.tmp", std::process::id()));
        fs::write(&temporary, "user-owned temporary file")
            .unwrap_or_else(|error| panic!("{error}"));

        assert!(scaffold_service(root, "accounts").is_err());
        assert_eq!(
            fs::read_to_string(&temporary).unwrap_or_default(),
            "user-owned temporary file"
        );
        assert_eq!(
            fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
            cargo
        );
        assert!(!root.join("services/accounts").exists());
        assert!(!root.join("axvora.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn service_scaffold_refuses_a_symlinked_services_directory() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path().join("workspace");
        let outside = directory.path().join("outside");
        fs::create_dir(&root).unwrap_or_else(|error| panic!("{error}"));
        fs::create_dir(&outside).unwrap_or_else(|error| panic!("{error}"));
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = []\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        symlink(&outside, root.join("services")).unwrap_or_else(|error| panic!("{error}"));

        assert!(scaffold_service(&root, "accounts").is_err());
        assert!(!outside.join("accounts").exists());
        assert!(!root.join("axvora.toml").exists());
    }

    #[test]
    fn parses_service_scaffold_command() {
        assert!(Cli::try_parse_from(["axvora", "service", "scaffold", "accounts"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "axvora",
                "service",
                "extract",
                "accounts",
                "--output",
                "/tmp/accounts-extracted",
                "--dry-run"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["axvora", "service", "disable", "accounts"]).is_ok());
        assert!(Cli::try_parse_from(["axvora", "service", "enable", "accounts"]).is_ok());
        assert!(Cli::try_parse_from(["axvora", "service", "remove", "accounts"]).is_ok());
        assert!(
            Cli::try_parse_from(["axvora", "service", "remove", "accounts", "--confirm"]).is_ok()
        );
    }

    #[test]
    fn parses_config_profile_override() {
        assert!(
            Cli::try_parse_from(["axvora", "config", "check", "--profile", "production"]).is_ok()
        );
    }

    #[test]
    fn service_remove_requires_confirmation_and_archives_files_without_data_loss() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        let cargo = "[workspace]\nresolver = '2'\nmembers = ['services/accounts']\n";
        let config = "# preserve comment\n[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[databases.accounts]\nurl = 'sqlite::memory:'\n";
        fs::write(root.join("Cargo.toml"), cargo).unwrap_or_else(|error| panic!("{error}"));
        fs::write(root.join("axvora.toml"), config).unwrap_or_else(|error| panic!("{error}"));
        let service_dir = root.join("services/accounts");
        fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
        fs::write(
            service_dir.join("service.toml"),
            "id = 'accounts'\nversion = '1.0.0'\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        fs::write(service_dir.join("customer-data.txt"), "retain records")
            .unwrap_or_else(|error| panic!("{error}"));
        let descriptors = [ServiceDescriptor::new(
            ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        )];

        let plan = remove_service(root, "accounts", false, &descriptors)
            .unwrap_or_else(|error| panic!("plan should succeed: {error}"));
        assert!(plan.contains("--confirm"));
        assert_eq!(
            fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(),
            cargo
        );
        assert_eq!(
            fs::read_to_string(root.join("axvora.toml")).unwrap_or_default(),
            config
        );
        assert!(service_dir.is_dir());

        remove_service(root, "accounts", true, &descriptors)
            .unwrap_or_else(|error| panic!("confirmed removal should succeed: {error}"));
        assert!(!service_dir.exists());
        let archive = root.join(".axvora-removed-services/accounts");
        assert_eq!(
            fs::read_to_string(archive.join("customer-data.txt")).unwrap_or_default(),
            "retain records"
        );
        let cargo: toml::Value =
            toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default())
                .unwrap_or_else(|error| panic!("valid Cargo manifest: {error}"));
        assert!(
            cargo["workspace"]["members"]
                .as_array()
                .is_some_and(|members| members.is_empty())
        );
        let config_source = fs::read_to_string(root.join("axvora.toml")).unwrap_or_default();
        let config: toml::Value = toml::from_str(&config_source)
            .unwrap_or_else(|error| panic!("valid application config: {error}"));
        assert!(config_source.contains("# preserve comment"));
        assert!(
            config
                .as_table()
                .and_then(|root| root.get("services"))
                .and_then(toml::Value::as_table)
                .is_none_or(toml::Table::is_empty)
        );
        assert_eq!(
            config["databases"]["accounts"]["url"].as_str(),
            Some("sqlite::memory:")
        );
    }

    #[test]
    fn service_remove_rejects_enabled_dependents_before_mutating_files() {
        use axvora_core::ServiceDependency;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = '2'\nmembers = ['services/accounts', 'services/orders']\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let config = "[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[services.orders]\nenabled = true\n";
        fs::write(root.join("axvora.toml"), config).unwrap_or_else(|error| panic!("{error}"));
        for service in ["accounts", "orders"] {
            let service_dir = root.join("services").join(service);
            fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
            fs::write(
                service_dir.join("service.toml"),
                format!("id = '{service}'\nversion = '1.0.0'\n"),
            )
            .unwrap_or_else(|error| panic!("{error}"));
        }
        let accounts = ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}"));
        let mut orders = ServiceDescriptor::new(
            ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        );
        orders
            .dependencies
            .push(ServiceDependency::required(accounts));
        let descriptors = [
            ServiceDescriptor::new(
                ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
                "1.0.0",
            ),
            orders,
        ];

        let result = remove_service(root, "accounts", true, &descriptors);
        assert!(result.is_err());
        assert!(root.join("services/accounts").is_dir());
        assert!(!root.join(".axvora-removed-services/accounts").exists());
        assert_eq!(
            fs::read_to_string(root.join("axvora.toml")).unwrap_or_default(),
            config
        );
    }

    #[test]
    fn disabling_a_required_service_preserves_config_and_service_files() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let root = directory.path();
        let config_path = root.join("axvora.toml");
        let original = "# keep this comment\n[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n\n[services.orders]\nenabled = false\n";
        fs::write(&config_path, original).unwrap_or_else(|error| panic!("{error}"));
        let service_dir = root.join("services/accounts");
        fs::create_dir_all(&service_dir).unwrap_or_else(|error| panic!("{error}"));
        fs::write(service_dir.join("data.txt"), "preserve me")
            .unwrap_or_else(|error| panic!("{error}"));
        let descriptors = [
            ServiceDescriptor::new(
                ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
                "1.0.0",
            ),
            ServiceDescriptor::new(
                ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
                "1.0.0",
            ),
        ];

        set_service_enabled(&config_path, "accounts", false, &descriptors)
            .unwrap_or_else(|error| panic!("disable should succeed: {error}"));

        let updated = fs::read_to_string(&config_path).unwrap_or_default();
        let config: toml::Value =
            toml::from_str(&updated).unwrap_or_else(|error| panic!("valid config: {error}"));
        assert!(updated.contains("# keep this comment"));
        assert_eq!(
            config["services"]["accounts"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(
            config["services"]["orders"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(
            fs::read_to_string(service_dir.join("data.txt")).unwrap_or_default(),
            "preserve me"
        );

        set_service_enabled(&config_path, "accounts", true, &descriptors)
            .unwrap_or_else(|error| panic!("enable should succeed: {error}"));
        let config: toml::Value =
            toml::from_str(&fs::read_to_string(&config_path).unwrap_or_default())
                .unwrap_or_else(|error| panic!("valid config: {error}"));
        assert_eq!(
            config["services"]["accounts"]["enabled"].as_bool(),
            Some(true)
        );
        assert_eq!(
            fs::read_to_string(service_dir.join("data.txt")).unwrap_or_default(),
            "preserve me"
        );
    }

    #[test]
    fn disabling_a_required_dependency_of_an_enabled_service_is_rejected() {
        use axvora_core::ServiceDependency;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let config_path = directory.path().join("axvora.toml");
        let original = "[application]\nname = 'shop'\n[services.accounts]\nenabled = true\n[services.orders]\nenabled = true\n";
        fs::write(&config_path, original).unwrap_or_else(|error| panic!("{error}"));
        let accounts = ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}"));
        let mut orders = ServiceDescriptor::new(
            ServiceId::new("orders").unwrap_or_else(|error| panic!("{error}")),
            "1.0.0",
        );
        orders
            .dependencies
            .push(ServiceDependency::required(accounts));
        let descriptors = [
            ServiceDescriptor::new(
                ServiceId::new("accounts").unwrap_or_else(|error| panic!("{error}")),
                "1.0.0",
            ),
            orders,
        ];

        let Err(error) = set_service_enabled(&config_path, "accounts", false, &descriptors) else {
            panic!("required dependency must remain enabled");
        };
        assert!(error.contains("requires service"));
        assert_eq!(
            fs::read_to_string(&config_path).unwrap_or_default(),
            original
        );
    }

    #[test]
    fn service_scaffold_does_not_duplicate_a_workspace_glob() {
        let manifest = "[workspace]\nmembers = [\"services/*\"]\n";
        let updated = add_workspace_member(manifest, "services/accounts")
            .unwrap_or_else(|error| panic!("workspace glob should be accepted: {error}"));
        let workspace: toml::Value = toml::from_str(&updated)
            .unwrap_or_else(|error| panic!("valid workspace TOML: {error}"));
        assert_eq!(
            workspace["workspace"]["members"]
                .as_array()
                .map(|array| array.len()),
            Some(1)
        );
    }

    #[test]
    fn parses_database_read_commands() {
        for args in [
            vec!["axvora", "db", "list"],
            vec!["axvora", "db", "inspect", "users"],
            vec!["axvora", "db", "health"],
            vec!["axvora", "db", "migrate", "--service", "orders"],
            vec![
                "axvora",
                "db",
                "migration",
                "create",
                "add_orders",
                "--service",
                "orders",
            ],
            vec!["axvora", "db", "migration", "status", "--service", "orders"],
            vec!["axvora", "db", "migration", "plan", "--service", "orders"],
            vec![
                "axvora",
                "db",
                "migration",
                "rollback",
                "--service",
                "orders",
                "--to",
                "0",
            ],
            vec![
                "axvora",
                "db",
                "migration",
                "rollback",
                "--service",
                "orders",
                "--to",
                "1700000000000000000",
                "--confirm",
            ],
        ] {
            assert!(
                Cli::try_parse_from(args.clone()).is_ok(),
                "failed to parse {args:?}"
            );
        }
    }

    #[cfg(feature = "migrations")]
    #[test]
    fn rollback_plan_orders_down_migrations_and_rejects_forward_only_changes() {
        let statuses = vec![
            axvora_db::MigrationStatus {
                version: 10,
                description: "create users".into(),
                state: axvora_db::MigrationState::Applied,
                reversible: true,
            },
            axvora_db::MigrationStatus {
                version: 20,
                description: "add index".into(),
                state: axvora_db::MigrationState::Applied,
                reversible: true,
            },
            axvora_db::MigrationStatus {
                version: 30,
                description: "pending change".into(),
                state: axvora_db::MigrationState::Pending,
                reversible: true,
            },
        ];
        let rollback = super::plan_migration_rollback(&statuses, 10)
            .unwrap_or_else(|error| panic!("rollback plan should be valid: {error}"));
        assert_eq!(
            rollback
                .iter()
                .map(|migration| migration.version)
                .collect::<Vec<_>>(),
            vec![20]
        );
        assert!(super::plan_migration_rollback(&statuses, 11).is_err());

        let mut forward_only = statuses;
        forward_only[1].reversible = false;
        assert!(super::plan_migration_rollback(&forward_only, 0).is_err());
    }

    #[test]
    fn database_inspection_never_displays_connection_credentials() {
        let config = DatabaseConfig::new(
            DatabaseId::new("users").unwrap_or_else(|error| panic!("valid test id: {error}")),
            "postgres://alice:secret@example.test/users",
        )
        .unwrap_or_else(|error| panic!("valid test config: {error}"));

        let output = database_inspection(&config).join("\n");
        assert!(output.contains("provider: postgres"));
        assert!(!output.contains("secret"));
        assert!(!output.contains("alice"));
        assert!(!output.contains("example.test"));
    }

    #[cfg(unix)]
    #[test]
    fn atomic_config_updates_preserve_restricted_permissions() {
        use super::atomic_write;
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("axvora.toml");
        fs::write(&path, "secret = 'reference only'\n").unwrap_or_else(|error| panic!("{error}"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .unwrap_or_else(|error| panic!("{error}"));

        atomic_write(&path, "secret = 'updated reference'\n")
            .unwrap_or_else(|error| panic!("atomic update should succeed: {error}"));

        assert_eq!(
            fs::metadata(path)
                .unwrap_or_else(|error| panic!("{error}"))
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn atomic_config_updates_refuse_symlink_targets() {
        use super::atomic_write;
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let target = directory.path().join("outside.toml");
        let link = directory.path().join("axvora.toml");
        fs::write(&target, "original = true\n").unwrap_or_else(|error| panic!("{error}"));
        symlink(&target, &link).unwrap_or_else(|error| panic!("{error}"));

        assert!(atomic_write(&link, "overwritten = true\n").is_err());
        assert_eq!(
            fs::read_to_string(target).unwrap_or_default(),
            "original = true\n"
        );
        assert!(
            fs::symlink_metadata(link)
                .unwrap_or_else(|error| panic!("{error}"))
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn creates_reversible_migration_pairs_by_default_and_rejects_path_traversal() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let created = create_migration_files("add_orders", directory.path(), true)
            .unwrap_or_else(|error| panic!("migration pair should be created: {error}"));

        assert_eq!(created.len(), 2);
        assert!(created.iter().all(|path| path.is_file()));
        assert!(
            created[0]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .ends_with("_add_orders.up.sql")
        );
        assert!(
            created[1]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .ends_with("_add_orders.down.sql")
        );
        assert_eq!(
            created[0]
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| &name[..name.len() - ".up.sql".len()]),
            created[1]
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| &name[..name.len() - ".down.sql".len()])
        );
        let simple = create_migration_files("legacy_style", directory.path(), false)
            .unwrap_or_else(|error| panic!("simple migration should be created: {error}"));
        assert_eq!(simple.len(), 1);
        assert!(
            simple[0]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .ends_with("_legacy_style.sql")
        );
        assert!(create_migration_files("../orders", directory.path(), true).is_err());
    }
}
