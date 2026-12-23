//! Read-only crypto diagnostics.
//!
//! This command validates configuration and inventory. It never loads key
//! material, connects to a provider, or performs a cryptographic operation.

use std::{collections::BTreeMap, fs, path::Path};

use axvora_crypto::{
    AssuranceStatus, CryptoInventory, KeyExchangeGroup, SecurityProfile, TlsVersion,
};
use serde::Serialize;

use crate::{
    config::load_application_config_for_profile,
    output::{Signal, human_status, stdout_line},
};

pub(super) fn status(
    file: &Path,
    profile: Option<&str>,
    inventory: Option<&Path>,
    json: bool,
) -> Result<(), String> {
    let report = report(file, profile, inventory)?;
    if json {
        let rendered = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        stdout_line(&rendered)?;
    } else {
        human_status(
            Signal::Info,
            &format!(
                "Crypto policy {} | profile={:?} tls={:?} hybrid_required={} groups={}",
                report.policy.version,
                report.policy.profile,
                report.policy.minimum_tls,
                report.policy.require_hybrid_key_exchange,
                report.policy.key_exchange_groups.len()
            ),
        );
        if let Some(inventory) = &report.inventory {
            human_status(
                Signal::Info,
                &format!(
                    "Crypto inventory {} | entries={} generated_at={}",
                    inventory.schema, inventory.entry_count, inventory.generated_at
                ),
            );
        }
        human_status(Signal::Success, "Crypto configuration is valid.");
    }
    Ok(())
}

fn report(
    file: &Path,
    profile: Option<&str>,
    inventory: Option<&Path>,
) -> Result<CryptoReport, String> {
    let config = load_application_config_for_profile(file, profile)?;
    let policy = config
        .crypto
        .as_ref()
        .ok_or_else(|| format!("{}: no [crypto] policy is configured", file.display()))?;
    policy
        .validate_now()
        .map_err(|error| format!("crypto policy is invalid: {error}"))?;

    let policy = PolicySummary {
        version: policy.version.as_str().to_owned(),
        profile: policy.profile,
        minimum_tls: policy.transport.minimum_version,
        key_exchange_groups: policy
            .transport
            .allowed_key_exchange_groups
            .iter()
            .copied()
            .collect(),
        require_hybrid_key_exchange: policy.transport.require_hybrid_key_exchange,
        allow_session_resumption: policy.transport.allow_session_resumption,
        allow_early_data: policy.transport.allow_early_data,
        require_peer_certificate: policy.authentication.require_peer_certificate,
        // Trust domains can name internal infrastructure, so the report keeps
        // only their count.
        trust_domain_count: policy.authentication.accepted_trust_domains.len(),
        signature_algorithm_count: policy.signatures.allowed_algorithms.len(),
        storage_algorithm_count: policy.storage.allowed_algorithms.len(),
        exception_count: policy.exceptions.len(),
    };

    let inventory = inventory.map(load_inventory).transpose()?;
    Ok(CryptoReport { policy, inventory })
}

fn load_inventory(path: &Path) -> Result<InventorySummary, String> {
    let source =
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let inventory: CryptoInventory = serde_json::from_str(&source)
        .map_err(|error| format!("{}: invalid crypto inventory JSON: {error}", path.display()))?;
    inventory
        .validate()
        .map_err(|error| format!("{}: invalid crypto inventory: {error}", path.display()))?;

    let mut assurance = BTreeMap::new();
    for entry in &inventory.entries {
        *assurance
            .entry(assurance_label(entry.status).to_owned())
            .or_insert(0usize) += 1;
    }
    Ok(InventorySummary {
        schema: inventory.schema,
        generated_at: inventory.generated_at,
        entry_count: inventory.entries.len(),
        entry_ids: inventory
            .entries
            .iter()
            .map(|entry| entry.id.clone())
            .collect(),
        assurance,
    })
}

fn assurance_label(status: AssuranceStatus) -> &'static str {
    match status {
        AssuranceStatus::Standardized => "standardized",
        AssuranceStatus::Proposed => "proposed",
        AssuranceStatus::Experimental => "experimental",
        AssuranceStatus::Implemented => "implemented",
        AssuranceStatus::ProductionVerified => "production_verified",
    }
}

#[derive(Debug, Serialize)]
struct CryptoReport {
    policy: PolicySummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    inventory: Option<InventorySummary>,
}

#[derive(Debug, Serialize)]
struct PolicySummary {
    version: String,
    profile: SecurityProfile,
    minimum_tls: TlsVersion,
    key_exchange_groups: Vec<KeyExchangeGroup>,
    require_hybrid_key_exchange: bool,
    allow_session_resumption: bool,
    allow_early_data: bool,
    require_peer_certificate: bool,
    trust_domain_count: usize,
    signature_algorithm_count: usize,
    storage_algorithm_count: usize,
    exception_count: usize,
}

#[derive(Debug, Serialize)]
struct InventorySummary {
    schema: String,
    generated_at: String,
    entry_count: usize,
    entry_ids: Vec<String>,
    assurance: BTreeMap<String, usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: &str = r#"[application]
name = "shop"
[crypto]
version = "v1"
profile = "standard"
exceptions = []
[crypto.transport]
minimum_version = "tls13"
allowed_key_exchange_groups = ["X25519"]
require_hybrid_key_exchange = false
allow_session_resumption = true
allow_early_data = false
[crypto.authentication]
require_peer_certificate = false
accepted_trust_domains = ["internal.example"]
[crypto.signatures]
allowed_algorithms = ["EdDSA"]
deprecated_after_unix_seconds = {}
[crypto.storage]
allowed_algorithms = ["AES-256-GCM"]
deprecated_after_unix_seconds = {}
"#;

    const INVENTORY: &str = r#"{
  "schema": "axvora.crypto-inventory/v1",
  "generated_at": "2026-12-06",
  "entries": [
    {
      "id": "transport.tls",
      "purpose": "Application TLS",
      "algorithms": ["TLS 1.3", "X25519MLKEM768"],
      "protocols": ["TLS 1.3"],
      "implementation": "rustls",
      "implementation_version": "0.23.48",
      "status": "experimental",
      "components": ["axvora-crypto"]
    },
    {
      "id": "signature.ml-dsa",
      "purpose": "Artifact signatures",
      "algorithms": ["ML-DSA-65"],
      "protocols": ["FIPS 204"],
      "implementation": "ml-dsa",
      "implementation_version": "0.1.2",
      "status": "implemented",
      "components": ["axvora-crypto"]
    }
  ]
}"#;

    fn project(files: &[(&str, &str)]) -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        for (name, content) in files {
            std::fs::write(directory.path().join(name), content)?;
        }
        Ok(directory)
    }

    #[test]
    fn validates_policy_and_inventory_without_exposing_trust_domains()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = project(&[("axvora.toml", POLICY), ("inventory.json", INVENTORY)])?;
        let report = report(
            &directory.path().join("axvora.toml"),
            None,
            Some(&directory.path().join("inventory.json")),
        )?;
        assert_eq!(report.policy.trust_domain_count, 1);
        assert_eq!(report.policy.key_exchange_groups.len(), 1);
        let inventory = report
            .inventory
            .as_ref()
            .ok_or("inventory summary missing")?;
        assert_eq!(inventory.entry_count, 2);
        assert_eq!(inventory.assurance.get("experimental"), Some(&1));
        assert_eq!(inventory.assurance.get("implemented"), Some(&1));
        let rendered = serde_json::to_string(&report)?;
        assert!(!rendered.contains("internal.example"));
        Ok(())
    }

    #[test]
    fn rejects_an_inventory_with_duplicate_ids() -> Result<(), Box<dyn std::error::Error>> {
        let duplicate = INVENTORY.replace("signature.ml-dsa", "transport.tls");
        let directory = project(&[("axvora.toml", POLICY), ("inventory.json", &duplicate)])?;
        let result = report(
            &directory.path().join("axvora.toml"),
            None,
            Some(&directory.path().join("inventory.json")),
        );
        assert!(result.is_err(), "duplicate inventory ids must fail");
        Ok(())
    }

    #[test]
    fn rejects_an_expired_policy_exception() -> Result<(), Box<dyn std::error::Error>> {
        let expired = POLICY.replace(
            "exceptions = []",
            "exceptions = [{ id = 'legacy', owner = 'security', rationale = 'migration', expires_at_unix_seconds = 1 }]",
        );
        let directory = project(&[("axvora.toml", &expired)])?;
        let result = report(&directory.path().join("axvora.toml"), None, None);
        assert!(result.is_err(), "expired exception must fail");
        Ok(())
    }

    #[test]
    fn rejects_a_missing_crypto_policy() -> Result<(), Box<dyn std::error::Error>> {
        let directory = project(&[("axvora.toml", "[application]\nname = \"shop\"\n")])?;
        let result = report(&directory.path().join("axvora.toml"), None, None);
        assert!(result.is_err(), "missing policy must fail");
        Ok(())
    }
}
