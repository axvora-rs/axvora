use std::{fs, path::Path};

use super::super::output::{Signal, human_line, human_status, stdout_line};

pub(super) fn status(file: &Path, profile: Option<&str>, json: bool) -> Result<(), String> {
    let source =
        fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let settings = axvora_host::ApplicationConfig::parse_ai_for_profile(&source, profile)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    print_ai_status(&settings, json)
}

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
        stdout_line(&serde_json::to_string_pretty(&status).map_err(|error| error.to_string())?)?;
    } else {
        human_status(
            Signal::Brand,
            &format!(
                "AI configuration | enabled={} providers={} models={} effective_local_only={}",
                settings.enabled,
                settings.providers.len(),
                settings.models.len(),
                settings.effective_local_only(),
            ),
        );
        for (id, provider) in &settings.providers {
            human_line(&format!(
                "  provider {id} | kind={} enabled={} local={}",
                provider.kind.as_str(),
                provider.enabled,
                provider.local,
            ));
        }
        for (id, model) in &settings.models {
            human_line(&format!(
                "  model {id} | provider={} enabled={} capabilities={}",
                model.provider,
                model.enabled,
                model.capabilities.join(","),
            ));
        }
        human_status(
            Signal::Info,
            "Runtime providers were not activated; credential values were not loaded.",
        );
    }
    Ok(())
}
