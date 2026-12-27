use std::{fs::OpenOptions, io::Read, path::Path};

use serde::Deserialize;

mod validation;

const MAX_MANIFEST_BYTES: u64 = 65_536;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModuleManifest {
    schema_version: u16,
    module: ModuleIdentity,
    compatibility: Compatibility,
    composition: Composition,
    lifecycle: Lifecycle,
    resources: Vec<ResourceContract>,
    inputs: Vec<InputContract>,
    trust: TrustBoundary,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleIdentity {
    id: String,
    version: String,
    name: String,
    kind: ModuleKind,
    description: String,
    license: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ModuleKind {
    Capability,
    ProviderIntegration,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Compatibility {
    axvora_min: String,
    axvora_max_exclusive: String,
    rust_min: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Composition {
    scopes: Vec<Scope>,
    requires: Vec<String>,
    provides: Vec<String>,
    conflicts: Vec<String>,
    before: Vec<String>,
    after: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Scope {
    CargoWorkspace,
    CargoPackage,
    Application,
    Service,
    Provider,
    ProviderInstance,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceContract {
    id: String,
    scope: Scope,
    sharing: Sharing,
    removal: Removal,
    drift: Drift,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Sharing {
    Exclusive,
    Shared,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Removal {
    RemoveWhenUnshared,
    Preserve,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Drift {
    Refuse,
    AdoptExplicitly,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputContract {
    id: String,
    kind: InputKind,
    required: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum InputKind {
    String,
    Boolean,
    Integer,
    SecretReference,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lifecycle {
    apply: ApplyBoundary,
    remove: RemovalBoundary,
    verification: Vec<Verification>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ApplyBoundary {
    EmbeddedOperation,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RemovalBoundary {
    OwnershipAware,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verification {
    Compile,
    Runtime,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustBoundary {
    publisher: PublisherClass,
    artifact: ArtifactClass,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PublisherClass {
    Official,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ArtifactClass {
    Embedded,
}

pub(crate) fn validate_file(path: &Path) -> Result<String, String> {
    crate::file_ops::ensure_regular_file(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!(
            "refusing unsafe module manifest path: {}",
            path.display()
        ));
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(format!(
            "{} exceeds the {} byte module manifest limit",
            path.display(),
            MAX_MANIFEST_BYTES
        ));
    }
    let mut source = String::new();
    file.by_ref()
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut source)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if source.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!(
            "{} exceeds the {} byte module manifest limit",
            path.display(),
            MAX_MANIFEST_BYTES
        ));
    }
    validate_source(&source)
}

pub(crate) fn validate_source(source: &str) -> Result<String, String> {
    if source.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!(
            "module manifest exceeds the {MAX_MANIFEST_BYTES} byte limit"
        ));
    }
    let manifest: ModuleManifest = toml::from_str(source)
        .map_err(|error| format!("invalid AXVORA module manifest: {error}"))?;
    validation::validate(&manifest)?;
    Ok(format!(
        "Valid AXVORA module manifest v{} for `{}` ({} {}). Metadata validation only; no module code or artifact was loaded.",
        manifest.schema_version, manifest.module.id, manifest.module.name, manifest.module.version
    ))
}

#[cfg(test)]
#[path = "module_manifest_tests.rs"]
mod tests;
