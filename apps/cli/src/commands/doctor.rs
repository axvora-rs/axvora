use std::{collections::BTreeSet, path::Path};

use axvora_host::validate_service_graph;

use super::super::{
    config::load_application_config,
    output::{Signal, human_line, human_status, stdout_line},
    service,
};

pub(super) fn execute(file: &Path, json: bool) -> Result<(), String> {
    let report = doctor_report(Path::new("."), file);
    if json {
        stdout_line(
            &serde_json::to_string_pretty(&report)
                .map_err(|error| format!("failed to render doctor report: {error}"))?,
        )?;
    } else {
        print_doctor_report(&report);
    }
    if report["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err("doctor found one or more issues".into())
    }
}

pub(crate) fn doctor_report(root: &Path, file: &Path) -> serde_json::Value {
    let mut checks = Vec::new();
    let manifest = root.join("Cargo.toml");
    let manifest_ok = manifest.is_file();
    checks.push(serde_json::json!({
        "name": "cargo-manifest",
        "status": if manifest_ok { "passed" } else { "failed" },
        "message": if manifest_ok { "Cargo.toml found" } else { "Cargo.toml not found" },
        "remediation": if manifest_ok {
            serde_json::Value::Null
        } else {
            serde_json::json!("Create a Cargo.toml here or run `axvora new <name>` in the parent directory")
        },
    }));

    let config_file = if file.is_absolute() {
        file.to_owned()
    } else {
        root.join(file)
    };
    let application = match load_application_config(&config_file) {
        Ok(config) => {
            checks.push(serde_json::json!({
                "name": "application-config",
                "status": "passed",
                "message": format!("Configuration valid for {}", config.name),
            }));
            serde_json::json!({
                "name": config.name,
                "environment": config.environment,
                "services": config.services.len(),
                "databases": config.databases.len(),
                "remote_services": config.remote_services.len(),
            })
        }
        Err(_) => {
            checks.push(serde_json::json!({
                "name": "application-config",
                "status": "failed",
                "message": format!(
                    "Could not load {}; run `axvora config check --file {}` for details",
                    file.display(),
                    file.display()
                ),
                "remediation": format!(
                    "Run `axvora config check --file {}` and fix the reported setting",
                    file.display()
                ),
            }));
            serde_json::Value::Null
        }
    };

    let (service_count, startup_order) = match service::service_manifests_at(root) {
        Ok(services) => {
            let descriptors = services
                .iter()
                .map(|(_, descriptor)| descriptor.clone())
                .collect::<Vec<_>>();
            match validate_service_graph(&descriptors, &BTreeSet::new()) {
                Ok(order) => {
                    checks.push(serde_json::json!({
                        "name": "service-graph",
                        "status": "passed",
                        "message": format!("{} service manifests valid", descriptors.len()),
                    }));
                    (
                        descriptors.len(),
                        order
                            .iter()
                            .map(|service| service.as_str().to_owned())
                            .collect::<Vec<_>>(),
                    )
                }
                Err(_) => {
                    checks.push(serde_json::json!({
                        "name": "service-graph",
                        "status": "failed",
                        "message": "Service dependencies are invalid; run `axvora service graph` for details",
                        "remediation": "Run `axvora service graph` and fix the reported dependency or capability",
                    }));
                    (descriptors.len(), Vec::new())
                }
            }
        }
        Err(_) => {
            checks.push(serde_json::json!({
                "name": "service-graph",
                "status": "failed",
                "message": "Could not load service manifests; run `axvora service graph` for details",
                "remediation": "Check services/*/service.toml with `axvora service list` and `axvora service graph`",
            }));
            (0, Vec::new())
        }
    };

    let ok = checks.iter().all(|check| check["status"] == "passed");
    serde_json::json!({
        "ok": ok,
        "checks": checks,
        "application": application,
        "services": {
            "count": service_count,
            "startup_order": startup_order,
        },
    })
}

fn print_doctor_report(report: &serde_json::Value) {
    human_line("AXVORA application diagnostics");
    if let Some(checks) = report["checks"].as_array() {
        for check in checks {
            let message = check["message"].as_str().unwrap_or("check failed");
            let signal = match check["status"].as_str() {
                Some("passed") => Signal::Success,
                _ => Signal::Error,
            };
            human_status(signal, message);
        }
    }
}
