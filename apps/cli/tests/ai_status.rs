use std::fs;

use std::process::Command;

#[test]
fn ai_status_reports_effective_configuration_without_loading_credentials_or_starting_runtime()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let config_path = directory.path().join("axvora.toml");
    fs::write(
        &config_path,
        r#"
[application]
name = "contracts"
environment = "production"

[ai]
enabled = true

[ai.providers.example]
kind = "openai_compatible"
enabled = true
endpoint = "https://api.example.test/v1"
credential_ref = "env:AI_STATUS_SECRET"
local = false
region = "eu-central-1"

[ai.models.assistant]
provider = "example"
capabilities = ["chat", "streaming"]
max_context_tokens = 8192
max_output_tokens = 1024

[ai.routing]
allowed_providers = ["example"]

[remote_services.billing]
url = "https://${AXVORA_AI_STATUS_MISSING_REMOTE_URL}"
token = "${AXVORA_AI_STATUS_MISSING_REMOTE_TOKEN}"

[databases.billing]
url = "${AXVORA_AI_STATUS_MISSING_DATABASE_URL}"
"#,
    )?;

    let output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .env("AI_STATUS_SECRET", "never-print-this-secret")
        .env_remove("AXVORA_AI_STATUS_MISSING_REMOTE_URL")
        .env_remove("AXVORA_AI_STATUS_MISSING_REMOTE_TOKEN")
        .env_remove("AXVORA_AI_STATUS_MISSING_DATABASE_URL")
        .args(["ai", "status", "--file"])
        .arg(&config_path)
        .arg("--json")
        .output()?;
    assert!(
        output.status.success(),
        "AI status failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(json["configured"], true);
    assert_eq!(json["ai_configuration_valid"], true);
    assert_eq!(json["runtime_activated"], false);
    assert_eq!(json["providers"][0]["id"], "example");
    assert_eq!(
        json["providers"][0]["credential_reference_configured"],
        true
    );
    assert_eq!(json["models"][0]["id"], "assistant");
    assert_eq!(json["diagnostics"]["credential_values_loaded"], false);
    let output = String::from_utf8(output.stdout)?;
    assert!(!output.contains("never-print-this-secret"));
    assert!(!output.contains("AI_STATUS_SECRET"));
    Ok(())
}
