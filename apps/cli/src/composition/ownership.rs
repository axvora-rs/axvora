use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use toml_edit::Table;

const MARKER_PREFIX: &str = "# axvora-managed-resource:v1 ";

/// Persists local ownership in a TOML table comment. The digest covers the
/// resource body and never stores its values (which may include credentials).
pub(crate) fn mark_managed(table: &mut Table, module_id: &str) {
    mark_with_provenance(table, module_id, "managed");
}

/// Records an explicit local adoption without treating equal content as proof.
pub(crate) fn mark_adopted(table: &mut Table, module_id: &str) {
    mark_with_provenance(table, module_id, "adopted");
}

fn mark_with_provenance(table: &mut Table, module_id: &str, provenance: &str) {
    let digest = resource_digest(table);
    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default();
    let mut updated = prefix.to_owned();
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!(
        "{MARKER_PREFIX}module={module_id} provenance={provenance} sha256={digest}\n"
    ));
    table.decor_mut().set_prefix(updated);
}

/// Removes only the AXVORA marker while preserving unrelated table comments.
pub(crate) fn clear_marker(table: &mut Table) {
    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default();
    let Some(marker) = prefix
        .lines()
        .find(|line| line.trim().starts_with(MARKER_PREFIX))
    else {
        return;
    };
    let updated = prefix.replacen(&format!("{marker}\n"), "", 1);
    table.decor_mut().set_prefix(if updated == "\n" {
        "".to_owned()
    } else {
        updated
    });
}

/// Records a service reference created by the CLI without storing config data.
pub(crate) fn record_owned_service_reference(
    table: &mut Table,
    service_id: &str,
) -> Result<(), String> {
    let marker = read_marker(table)
        .map_err(|_| "database ownership marker is malformed".to_owned())?
        .ok_or_else(|| "database ownership marker is missing".to_owned())?;
    if marker.owned_services.contains(service_id) {
        return Ok(());
    }
    let mut updated = marker;
    updated.owned_services.insert(service_id.to_owned());
    replace_marker(table, &updated);
    Ok(())
}

pub(crate) fn owned_service_references(table: &Table) -> Result<BTreeSet<String>, String> {
    read_marker(table)
        .map(|marker| {
            marker
                .map(|marker| marker.owned_services)
                .unwrap_or_default()
        })
        .map_err(|_| "database ownership marker is malformed".to_owned())
}

pub(crate) fn clear_owned_service_reference(
    table: &mut Table,
    service_id: &str,
) -> Result<(), String> {
    let Some(mut marker) =
        read_marker(table).map_err(|_| "database ownership marker is malformed".to_owned())?
    else {
        return Err("database ownership marker is missing".to_owned());
    };
    marker.owned_services.remove(service_id);
    replace_marker(table, &marker);
    Ok(())
}

/// Reads the local ownership marker and reports content drift independently.
/// A missing marker means external provenance; a malformed marker is unknown.
pub(crate) fn inspect_marker(table: &Table) -> (ResourceProvenance, ResourceDrift) {
    let marker = match read_marker(table) {
        Ok(Some(marker)) => marker,
        Ok(None) => {
            return (
                ResourceProvenance::PreExistingExternal,
                ResourceDrift::InSync,
            );
        }
        Err(drift) => return (ResourceProvenance::Unknown, drift),
    };
    let drift = if resource_digest(table) == marker.digest {
        ResourceDrift::InSync
    } else {
        ResourceDrift::Modified
    };
    let provenance = match marker.provenance.as_str() {
        "managed" => ResourceProvenance::ManagedBy {
            module_id: marker.module_id,
        },
        "adopted" => ResourceProvenance::AdoptedBy {
            module_id: marker.module_id,
        },
        _ => return (ResourceProvenance::Unknown, ResourceDrift::Unknown),
    };
    (provenance, drift)
}

#[derive(Clone, Debug)]
struct MarkerRecord {
    module_id: String,
    provenance: String,
    digest: String,
    owned_services: BTreeSet<String>,
}

fn read_marker(table: &Table) -> Result<Option<MarkerRecord>, ResourceDrift> {
    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default();
    let markers = prefix
        .lines()
        .filter(|line| line.trim().starts_with(MARKER_PREFIX))
        .collect::<Vec<_>>();
    if markers.is_empty() {
        return Ok(None);
    }
    if markers.len() != 1 {
        return Err(ResourceDrift::Conflicting);
    }
    let fields = markers[0]
        .trim()
        .strip_prefix(MARKER_PREFIX)
        .ok_or(ResourceDrift::Unknown)?
        .split_whitespace()
        .collect::<Vec<_>>();
    if !(3..=4).contains(&fields.len()) {
        return Err(ResourceDrift::Unknown);
    }
    let module_id = fields[0]
        .strip_prefix("module=")
        .filter(|value| !value.is_empty())
        .ok_or(ResourceDrift::Unknown)?;
    let provenance = fields[1]
        .strip_prefix("provenance=")
        .filter(|value| matches!(*value, "managed" | "adopted"))
        .ok_or(ResourceDrift::Unknown)?;
    let digest = fields[2]
        .strip_prefix("sha256=")
        .filter(|value| valid_digest(value))
        .ok_or(ResourceDrift::Unknown)?;
    let owned_services = if let Some(services) = fields.get(3) {
        services
            .strip_prefix("owned-services=")
            .ok_or(ResourceDrift::Unknown)?
            .split(',')
            .filter(|encoded| !encoded.is_empty())
            .map(decode_service_id)
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| ResourceDrift::Unknown)?
    } else {
        BTreeSet::new()
    };
    Ok(Some(MarkerRecord {
        module_id: module_id.to_owned(),
        provenance: provenance.to_owned(),
        digest: digest.to_owned(),
        owned_services,
    }))
}

fn replace_marker(table: &mut Table, marker: &MarkerRecord) {
    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default();
    let Some(line) = prefix
        .lines()
        .find(|line| line.trim().starts_with(MARKER_PREFIX))
    else {
        return;
    };
    let services = if marker.owned_services.is_empty() {
        String::new()
    } else {
        let encoded = marker
            .owned_services
            .iter()
            .map(|service| encode_service_id(service))
            .collect::<Vec<_>>()
            .join(",");
        format!(" owned-services={encoded}")
    };
    let replacement = format!(
        "{MARKER_PREFIX}module={} provenance={} sha256={}{}",
        marker.module_id, marker.provenance, marker.digest, services
    );
    let updated = prefix.replacen(line, &replacement, 1);
    table.decor_mut().set_prefix(updated);
}

fn encode_service_id(service_id: &str) -> String {
    service_id
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_service_id(encoded: &str) -> Result<String, ()> {
    if encoded.is_empty() || !encoded.len().is_multiple_of(2) {
        return Err(());
    }
    let (pairs, remainder) = encoded.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(());
    }
    let bytes = pairs
        .iter()
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16).ok_or(())?;
            let low = (pair[1] as char).to_digit(16).ok_or(())?;
            Ok(((high << 4) | low) as u8)
        })
        .collect::<Result<Vec<_>, ()>>()?;
    String::from_utf8(bytes).map_err(|_| ())
}

fn resource_digest(table: &Table) -> String {
    let prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .unwrap_or_default();
    let suffix = table
        .decor()
        .suffix()
        .and_then(|suffix| suffix.as_str())
        .unwrap_or_default();
    let prefix_comments = resource_comments(prefix);
    let suffix_comments = resource_comments(suffix);
    let canonical = format!("{prefix_comments}\n{table}\n{suffix_comments}");
    let digest = Sha256::digest(canonical.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn resource_comments(decor: &str) -> String {
    decor
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim().starts_with(MARKER_PREFIX))
        .collect::<Vec<_>>()
        .join("\n")
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Where a resource came from. Content equality never grants AXVORA ownership.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResourceProvenance {
    PreExistingExternal,
    ManagedBy { module_id: String },
    AdoptedBy { module_id: String },
    Unknown,
}

/// Sharing is tracked independently from provenance and content drift.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResourceSharing {
    Exclusive,
    Shared { required_by: BTreeSet<String> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceDrift {
    InSync,
    Modified,
    Missing,
    Conflicting,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemovalDecision {
    Remove,
    PreserveShared { required_by: BTreeSet<String> },
    Refuse { reason: &'static str },
}

pub fn assess_removal(
    module_id: &str,
    provenance: &ResourceProvenance,
    sharing: &ResourceSharing,
    drift: ResourceDrift,
) -> RemovalDecision {
    if drift != ResourceDrift::InSync {
        return RemovalDecision::Refuse {
            reason: "resource is missing, modified, conflicting, or has unknown drift",
        };
    }
    let owner = match provenance {
        ResourceProvenance::ManagedBy { module_id }
        | ResourceProvenance::AdoptedBy { module_id } => module_id,
        ResourceProvenance::PreExistingExternal => {
            return RemovalDecision::Refuse {
                reason: "pre-existing external resources are not removed by a module",
            };
        }
        ResourceProvenance::Unknown => {
            return RemovalDecision::Refuse {
                reason: "resource ownership is unknown",
            };
        }
    };
    if owner != module_id {
        return RemovalDecision::Refuse {
            reason: "resource is owned by another module",
        };
    }
    if let ResourceSharing::Shared { required_by } = sharing {
        let remaining = required_by
            .iter()
            .filter(|required_by| required_by.as_str() != module_id)
            .cloned()
            .collect::<BTreeSet<_>>();
        if !remaining.is_empty() {
            return RemovalDecision::PreserveShared {
                required_by: remaining,
            };
        }
    }
    RemovalDecision::Remove
}

pub(crate) fn require_removable(
    module_id: &str,
    provenance: &ResourceProvenance,
    sharing: &ResourceSharing,
    drift: ResourceDrift,
) -> Result<(), String> {
    match assess_removal(module_id, provenance, sharing, drift) {
        RemovalDecision::Remove => Ok(()),
        RemovalDecision::PreserveShared { required_by } => Err(format!(
            "resource is still required by {}; removal was refused",
            required_by.into_iter().collect::<Vec<_>>().join(", ")
        )),
        RemovalDecision::Refuse { reason } => Err(format!("resource removal refused: {reason}")),
    }
}

#[cfg(test)]
#[path = "ownership/tests.rs"]
mod tests;
