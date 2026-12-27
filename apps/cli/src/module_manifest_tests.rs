#[cfg(unix)]
use super::validate_file;
use super::validate_source;
#[cfg(unix)]
use std::{fs, path::Path};

const VALID: &str = r#"
schema_version = 1

[module]
id = "axvora.database.sqlite"
version = "1.0.0"
name = "SQLite"
kind = "provider_integration"
description = "Official SQLite provider composition."
license = "Apache-2.0"

[compatibility]
axvora_min = "0.2.2"
axvora_max_exclusive = "0.3.0"
rust_min = "1.94.0"

[composition]
scopes = ["application", "provider_instance"]
requires = []
provides = ["database.sqlite"]
conflicts = []
before = []
after = []

[[resources]]
id = "cargo-feature.axvora.sqlite-migrations"
scope = "cargo_package"
sharing = "shared"
removal = "preserve"
drift = "refuse"

[[inputs]]
id = "database.url"
kind = "secret_reference"
required = true

[lifecycle]
apply = "embedded_operation"
remove = "ownership_aware"
verification = ["compile", "runtime"]

[trust]
publisher = "official"
artifact = "embedded"
"#;

#[test]
fn accepts_a_valid_embedded_module_contract() {
    let result = validate_source(VALID);
    assert!(result.is_ok(), "{result:?}");
    assert!(result.is_ok_and(|message| message.contains("no module code or artifact was loaded")));
}

#[test]
fn rejects_unknown_fields_and_untrusted_execution_boundaries() {
    let unknown = format!("{VALID}\n[activation]\nshell = \"cargo build\"\n");
    assert!(validate_source(&unknown).is_err());

    let remote = VALID.replace("artifact = \"embedded\"", "artifact = \"remote\"");
    assert!(validate_source(&remote).is_err());
}

#[test]
fn rejects_invalid_versions_duplicate_capabilities_and_self_ordering() {
    assert!(validate_source(&VALID.replace("version = \"1.0.0\"", "version = \"v1\"")).is_err());
    let duplicate = VALID.replace(
        "provides = [\"database.sqlite\"]",
        "provides = [\"database.sqlite\", \"database.sqlite\"]",
    );
    assert!(validate_source(&duplicate).is_err());
    let self_order = VALID.replace("after = []", "after = [\"axvora.database.sqlite\"]");
    assert!(validate_source(&self_order).is_err());
    let invalid_range = VALID.replace(
        "axvora_max_exclusive = \"0.3.0\"",
        "axvora_max_exclusive = \"0.2.2\"",
    );
    assert!(validate_source(&invalid_range).is_err());
}

#[test]
fn rejects_conflicting_order_edges_and_unqualified_module_references() {
    let opposing_order = VALID
        .replace("before = []", "before = [\"axvora.auth\"]")
        .replace("after = []", "after = [\"axvora.auth\"]");
    assert!(validate_source(&opposing_order).is_err());

    let unqualified_order = VALID.replace("before = []", "before = [\"auth\"]");
    assert!(validate_source(&unqualified_order).is_err());

    let unqualified_conflict = VALID.replace("conflicts = []", "conflicts = [\"auth\"]");
    assert!(validate_source(&unqualified_conflict).is_err());
}

#[test]
fn rejects_a_capability_required_from_the_module_itself() {
    let self_requirement = VALID.replace("requires = []", "requires = [\"database.sqlite\"]");
    assert!(validate_source(&self_requirement).is_err());
}

#[test]
fn rejects_oversized_manifest_before_deserialization() {
    let source = format!("{}#{}", VALID, "x".repeat(65_536));
    assert!(validate_source(&source).is_err());
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_manifest_paths() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let target = directory.path().join("target.toml");
    let link = directory.path().join("module.toml");
    fs::write(&target, VALID)?;
    std::os::unix::fs::symlink(Path::new("target.toml"), &link)?;
    assert!(validate_file(&link).is_err());
    Ok(())
}
