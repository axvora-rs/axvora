use std::{collections::BTreeSet, path::Path};

use axvora_host::validate_service_graph;

use crate::composition::{ProjectInspection, recover};

#[cfg(feature = "ai-config")]
use super::cli::AiCommand;
#[cfg(feature = "crypto-config")]
use super::cli::CryptoCommand;

use super::service::{
    compose, remove_service, scaffold_service, service_manifests, set_service_enabled,
};
use super::{
    add,
    cli::{
        ApiCommand, Cli, Command, ConfigCommand, GraphFormat, ModuleCommand, RemoveCommand,
        ResourceCommand, ServiceCommand,
    },
    config::load_application_config_for_profile,
    database, extract,
    output::{Signal, human_line, human_status, stdout_line, stdout_text},
    project,
};

#[cfg(feature = "ai-config")]
mod ai;
#[cfg(feature = "crypto-config")]
mod crypto;
mod deploy;
mod doctor;

#[cfg(test)]
pub(super) use doctor::doctor_report;

pub(super) async fn execute(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::New {
            name,
            directory,
            sqlite,
            runtime_path,
        } => {
            let framework_root = project::local_framework_root_optional()?;
            let path = project::new_project(
                &directory,
                framework_root.as_deref(),
                &name,
                sqlite,
                runtime_path.as_deref(),
            )?;
            human_status(
                Signal::Success,
                &format!("Created AXVORA project `{name}` at {}", path.display()),
            );
            Ok(())
        }
        Command::Doctor { file, json } => doctor::execute(&file, json),
        Command::Dev {
            interval_ms,
            debounce_ms,
            ignore_paths,
            package,
            bin,
        } => {
            super::dev::execute(
                Path::new("."),
                interval_ms,
                debounce_ms,
                &ignore_paths,
                package.as_deref(),
                bin.as_deref(),
            )
            .await
        }
        Command::Test { package } => {
            super::dev::run_tests(Path::new("."), package.as_deref()).await
        }
        Command::Build {
            package,
            bin,
            release,
        } => {
            let path =
                super::dev::build(Path::new("."), package.as_deref(), bin.as_deref(), release)
                    .await?;
            human_status(Signal::Success, &format!("Built {}", path.display()));
            Ok(())
        }
        Command::Add { command } => add::execute(command),
        Command::Remove { command } => match command {
            RemoveCommand::Database {
                name,
                file,
                manifest,
            } => {
                let message = add::remove_database(&file, &manifest, &name)?;
                human_status(Signal::Info, &message);
                Ok(())
            }
            RemoveCommand::DatabaseProvider {
                provider,
                file,
                manifest,
            } => {
                let message = add::remove_database_provider(&file, &manifest, &provider)?;
                human_status(Signal::Info, &message);
                Ok(())
            }
        },
        Command::Recover { manifest } => {
            let inspection = ProjectInspection::inspect(&manifest)?;
            let message = recover(&inspection.application.root)?;
            human_status(Signal::Info, &message);
            Ok(())
        }
        Command::Module { command } => match command {
            ModuleCommand::Validate { file } => {
                let message = crate::module_manifest::validate_file(&file)?;
                human_status(Signal::Success, &message);
                Ok(())
            }
        },
        Command::Api { command } => match command {
            ApiCommand::Routes { json } => super::api::routes(Path::new("."), json),
            ApiCommand::Openapi { output } => {
                super::api::openapi(Path::new("."), output.as_deref())
            }
            ApiCommand::Sdk { output } => super::api::sdk(Path::new("."), &output),
            ApiCommand::Request {
                method,
                url,
                body_file,
                save_request,
                debug,
            } => {
                super::api::request(
                    Path::new("."),
                    method,
                    &url,
                    body_file.as_deref(),
                    save_request,
                    debug,
                )
                .await
            }
            ApiCommand::Inspect { id, json } => super::api::inspect(Path::new("."), &id, json),
            ApiCommand::History => super::api::history(Path::new(".")),
            ApiCommand::TestDraft(args) => super::api_test::generate(Path::new("."), &args).await,
            ApiCommand::Replay {
                id,
                confirm,
                url,
                body_file,
            } => {
                if !confirm {
                    return Err("replaying a request requires --confirm".into());
                }
                super::api::replay(Path::new("."), &id, url.as_deref(), body_file.as_deref()).await
            }
            ApiCommand::Curl { id, url, body_file } => {
                super::api::curl_command(Path::new("."), &id, url.as_deref(), body_file.as_deref())
            }
        },
        Command::Config { command } => match command {
            ConfigCommand::Check { file, profile } => {
                let config = load_application_config_for_profile(&file, profile.as_deref())?;
                human_status(
                    Signal::Success,
                    &format!(
                        "Configuration valid | application={} environment={} services={} databases={} remote_services={}",
                        config.name,
                        config.environment,
                        config.services.len(),
                        config.databases.len(),
                        config.remote_services.len()
                    ),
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
            } => ai::status(&file, profile.as_deref(), json),
        },
        #[cfg(feature = "crypto-config")]
        Command::Crypto { command } => match command {
            CryptoCommand::Status {
                file,
                profile,
                inventory,
                json,
            } => crypto::status(&file, profile.as_deref(), inventory.as_deref(), json),
        },
        Command::Service { command } => match command {
            ServiceCommand::Scaffold { name } => {
                let path = scaffold_service(Path::new("."), &name)?;
                human_status(
                    Signal::Success,
                    &format!("Scaffolded service `{name}` at {}", path.display()),
                );
                Ok(())
            }
            ServiceCommand::Extract {
                name,
                output,
                dry_run: _,
                confirm,
            } => {
                let result = extract::extract_service(Path::new("."), &name, &output, confirm)?;
                human_status(Signal::Info, &result);
                Ok(())
            }
            ServiceCommand::Compose { services, output } => compose(&services, output.as_deref()),
            ServiceCommand::List => {
                let services = service_manifests()?;
                if services.is_empty() {
                    human_line("No service manifests found under services/");
                } else {
                    for (_, descriptor) in services {
                        human_line(&format!("  {}  v{}", descriptor.id, descriptor.version));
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
                        stdout_line(
                            &serde_json::to_string_pretty(&graph)
                                .map_err(|error| error.to_string())?,
                        )?;
                    }
                    GraphFormat::Mermaid => {
                        stdout_line("flowchart TD")?;
                        stdout_line(&format!(
                            "    %% startup order: {}",
                            order
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))?;
                        for descriptor in &descriptors {
                            stdout_line(&format!("    {}[\"{}\"]", descriptor.id, descriptor.id))?;
                        }
                        for descriptor in &descriptors {
                            for dependency in &descriptor.dependencies {
                                stdout_line(&format!(
                                    "    {} --> {}",
                                    dependency.service, descriptor.id
                                ))?;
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
                stdout_text(&content)?;
                Ok(())
            }
            ServiceCommand::Disable { name, file } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                set_service_enabled(&file, &name, false, &descriptors)?;
                human_status(
                    Signal::Success,
                    &format!("Disabled service `{name}`; its files and data were preserved."),
                );
                Ok(())
            }
            ServiceCommand::Enable { name, file } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                set_service_enabled(&file, &name, true, &descriptors)?;
                human_status(Signal::Success, &format!("Enabled service `{name}`."));
                Ok(())
            }
            ServiceCommand::Remove { name, confirm } => {
                let descriptors = service_manifests()?
                    .into_iter()
                    .map(|(_, descriptor)| descriptor)
                    .collect::<Vec<_>>();
                let result = remove_service(Path::new("."), &name, confirm, &descriptors)?;
                human_status(Signal::Info, &result);
                Ok(())
            }
        },
        Command::Resource { command } => match command {
            ResourceCommand::Scaffold {
                name,
                dry_run,
                database,
            } => {
                super::resource::scaffold(Path::new("."), &name, dry_run, database.as_deref()).await
            }
        },
        Command::Db { command } => database::execute_database(command).await,
        Command::Deploy { command } => deploy::execute(command).await,
    }
}
