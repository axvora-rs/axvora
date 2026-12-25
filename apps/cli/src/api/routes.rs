use std::{collections::BTreeSet, fs, path::Path};

use axvora_core::{ServiceDescriptor, ServiceId};
use serde_json::Value;

use super::super::{
    output::{Signal, human_line, human_status, stdout_line, stdout_text},
    service::service_manifests_at,
};

pub(crate) fn routes(root: &Path, as_json: bool) -> Result<(), String> {
    let services = service_manifests_at(root)?;
    let entries = route_entries(
        &services
            .iter()
            .map(|(_, service)| service)
            .collect::<Vec<_>>(),
    )?;
    if as_json {
        stdout_line(&serde_json::to_string_pretty(&entries).map_err(|error| error.to_string())?)?;
    } else if entries.is_empty() {
        human_line("No API route contracts found in services/*/service.toml");
    } else {
        for route in entries {
            human_line(&format!(
                "  {:<7} {}  [{}]",
                route.method, route.path, route.service
            ));
        }
    }
    Ok(())
}

pub(crate) fn openapi(root: &Path, output: Option<&Path>) -> Result<(), String> {
    let document = document(root)?;
    write_document(&document, output)
}

pub(crate) fn sdk(root: &Path, output: &Path) -> Result<(), String> {
    let doc = document(root)?;
    let names = named_resource_services(&doc);
    if names.is_empty() {
        return Err("No declared named-resource-v1 services".into());
    }
    let content =
        include_str!("resource.ts").replace("@RESOURCES@", &serde_json::json!(names).to_string());
    super::super::file_ops::write_new_file(output, &content).map_err(|e| e.to_string())
}

fn document(root: &Path) -> Result<Value, String> {
    let services = service_manifests_at(root)?;
    let mut names = BTreeSet::new();
    for (file, service) in &services {
        if super::contracts::declared_resource(file)? {
            if service.routes.len() != 5 {
                return Err("Expected exactly five distinct resource routes per service".into());
            }
            if !names.insert(service.id.to_string()) {
                return Err("Expected exactly five distinct resource routes per service".into());
            }
        }
    }
    let mut descriptors = services.into_iter().map(|(_, d)| d).collect::<Vec<_>>();
    axvora_host::openapi::apply_named_resource_contracts(&mut descriptors, &names)
        .map_err(|error| error.to_string())?;

    let title = application_name(root);
    let version = application_version(root);
    let doc = axvora_host::openapi::service_contract_document(&title, &version, &descriptors)
        .map_err(|error| error.to_string())?;
    let mut value = serde_json::to_value(&doc).map_err(|error| error.to_string())?;
    // Manifest export describes declared service contracts only (no host health routes).
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "info".to_owned(),
            serde_json::json!({
                "title": title,
                "version": version,
                "description": "Generated from AXVORA service route contracts using Utoipa. Operations without declared request/response contracts are marked incomplete. No host runtime health routes are included."
            }),
        );
    }
    Ok(value)
}

fn named_resource_services(doc: &Value) -> Vec<String> {
    let mut names = BTreeSet::new();
    if let Some(paths) = doc.get("paths").and_then(Value::as_object) {
        for item in paths.values() {
            if let Some(obj) = item.as_object() {
                for op in obj.values() {
                    if op.get("x-axvora-contract").and_then(Value::as_str)
                        == Some("named-resource-v1")
                        && let Some(tag) = op
                            .get("tags")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                    {
                        names.insert(tag.to_owned());
                    }
                }
            }
        }
    }
    names.into_iter().collect()
}

fn write_document(document: &Value, output: Option<&Path>) -> Result<(), String> {
    let content = serde_json::to_string_pretty(document)
        .map_err(|error| format!("failed to render OpenAPI document: {error}"))?;
    if let Some(output) = output {
        super::super::file_ops::write_new_file(output, &content)
            .map_err(|error| format!("failed to create {}: {error}", output.display()))?;
        human_status(
            Signal::Success,
            &format!("Wrote OpenAPI route contracts to {}", output.display()),
        );
    } else {
        stdout_text(&content)?;
    }
    Ok(())
}

#[derive(serde::Serialize)]
pub(super) struct RouteEntry<'a> {
    service: &'a ServiceId,
    pub(super) method: String,
    path: &'a str,
}

pub(super) fn route_entries<'a>(
    services: &[&'a ServiceDescriptor],
) -> Result<Vec<RouteEntry<'a>>, String> {
    let mut entries = Vec::new();
    for service in services {
        for route in &service.routes {
            let method = route.method.to_ascii_uppercase();
            if !matches!(
                method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ) {
                return Err(format!(
                    "service `{}` declares unsupported HTTP method `{}`",
                    service.id, route.method
                ));
            }
            if !route.path.starts_with('/') || route.path.contains(['?', '#']) {
                return Err(format!(
                    "service `{}` declares invalid route path `{}`",
                    service.id, route.path
                ));
            }
            entries.push(RouteEntry {
                service: &service.id,
                method,
                path: &route.path,
            });
        }
    }
    entries.sort_by(|left, right| {
        left.path
            .cmp(right.path)
            .then_with(|| left.method.cmp(&right.method))
            .then_with(|| left.service.as_str().cmp(right.service.as_str()))
    });
    Ok(entries)
}

fn application_name(root: &Path) -> String {
    read_toml(root.join("axvora.toml"))
        .as_ref()
        .and_then(|config| config.get("application"))
        .and_then(|application| application.get("name"))
        .and_then(toml::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("AXVORA API")
        .to_owned()
}

fn application_version(root: &Path) -> String {
    // Prefer explicit application version, then Cargo package/workspace version.
    if let Some(version) = read_toml(root.join("axvora.toml"))
        .as_ref()
        .and_then(|config| config.get("application"))
        .and_then(|application| application.get("version"))
        .and_then(toml::Value::as_str)
        .filter(|v| !v.trim().is_empty())
    {
        return version.to_owned();
    }
    if let Some(version) = read_toml(root.join("Cargo.toml"))
        .as_ref()
        .and_then(cargo_package_version)
    {
        return version;
    }
    env!("CARGO_PKG_VERSION").to_owned()
}

fn read_toml(path: std::path::PathBuf) -> Option<toml::Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|source| toml::from_str::<toml::Value>(&source).ok())
}

fn cargo_package_version(value: &toml::Value) -> Option<String> {
    if let Some(version) = value
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
    {
        return Some(version.to_owned());
    }
    value
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
        .map(ToOwned::to_owned)
}
