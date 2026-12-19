use std::{collections::BTreeMap, fs, path::Path};

use axvora_core::{ServiceDescriptor, ServiceId};
use serde_json::{Map, Value, json};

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
    let names = doc["paths"]
        .as_object()
        .ok_or("Missing paths")?
        .values()
        .filter(|v| v["post"]["x-axvora-contract"] == "named-resource-v1")
        .map(|v| v["post"]["tags"][0].as_str().ok_or("Missing service"))
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        return Err("No declared named-resource-v1 services".into());
    }
    let content = include_str!("resource.ts").replace("@RESOURCES@", &json!(names).to_string());
    super::super::file_ops::write_new_file(output, &content).map_err(|e| e.to_string())
}

fn document(root: &Path) -> Result<Value, String> {
    let services = service_manifests_at(root)?;
    let mut resources = std::collections::BTreeSet::new();
    for (file, service) in &services {
        if super::contracts::declared_resource(file)?
            && (service.routes.len() != 5 || !resources.insert(service.id.as_str()))
        {
            return Err("Expected exactly five distinct resource routes per service".into());
        }
    }
    let descriptors = services
        .iter()
        .map(|(_, service)| service)
        .collect::<Vec<_>>();
    let entries = route_entries(&descriptors)?;
    let mut paths = BTreeMap::<String, Map<String, Value>>::new();
    for (operation_index, route) in entries.into_iter().enumerate() {
        let method = route.method.to_ascii_lowercase();
        let path = route.path.to_owned();
        let service = route.service.as_str();
        let operation_id = format!("operation_{:04}", operation_index + 1);
        let mut operation = json!({
            "x-axvora-contract":"incomplete",
            "operationId": operation_id,
            "tags": [service],
            "responses": {
                "default": {"description": "Response contract is not declared in the service manifest."}
            }
        });
        let resource = resources.contains(service);
        operation["parameters"] = json!(super::contracts::parameters(&path, resource)?);
        if resource {
            super::contracts::describe(&mut operation, &method, &path, service)?;
        }
        if paths
            .entry(path.clone())
            .or_default()
            .insert(method.clone(), operation)
            .is_some()
        {
            return Err(format!(
                "more than one service declares {method} {path}; OpenAPI operation would be ambiguous"
            ));
        }
    }
    let document = json!({
        "openapi": "3.1.0",
        "info": {
            "title": application_name(root),
            "version": "0.1.0",
            "description": "Generated from AXVORA service route contracts. Undeclared operations are marked incomplete."
        },
        "paths": paths
    });
    Ok(document)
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
    let config = fs::read_to_string(root.join("axvora.toml"))
        .ok()
        .and_then(|source| toml::from_str::<toml::Value>(&source).ok());
    config
        .as_ref()
        .and_then(|config| config.get("application"))
        .and_then(|application| application.get("name"))
        .and_then(toml::Value::as_str)
        .unwrap_or("AXVORA API")
        .to_owned()
}
