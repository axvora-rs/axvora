//! Executable guard for vision requirement V-ISO-06.
//!
//! "Fail-safe errors and reduced attack surface" is accepted when:
//!
//! 1. errors do not leak secrets,
//! 2. unsafe code is forbidden, and
//! 3. optional capabilities are off by default.
//!
//! Each check is a small pure function exercised both against the real
//! workspace and against known-bad fixtures in [`guard_self_test`], so a
//! regression in the detector itself is caught too.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

use axvora_db::DatabaseError;
use axvora_host::{ApplicationConfig, ConfigurationError, HostError};

// ---------------------------------------------------------------------------
// Detectors (shared by the real checks and the self-test)
// ---------------------------------------------------------------------------

/// Feature names that always denote an opt-in network/service/cloud
/// capability. A default feature that reaches one of these is a leak.
const CAPABILITY_MARKERS: &[&str] = &[
    "ai",
    "api",
    "audit",
    "auth",
    "authz",
    "azure",
    "calendar",
    "crypto",
    "database",
    "documents",
    "flags",
    "http",
    "i18n",
    "integration",
    "jobs",
    "jwt",
    "ldap",
    "messaging",
    "mcp",
    "migrations",
    "mysql",
    "notifications",
    "observability",
    "oidc",
    "openbao",
    "otlp",
    "postgres",
    "query",
    "redis",
    "resilience",
    "s3",
    "service-http",
    "smtp",
    "sqlite",
    "storage",
    "tenancy",
    "transfer",
    "workflow",
];

fn capability_named(name: &str) -> bool {
    CAPABILITY_MARKERS.iter().any(|marker| {
        name == *marker
            || name
                .strip_prefix(marker)
                .is_some_and(|rest| rest.starts_with('-') || rest.starts_with('_'))
    })
}

fn optional_dependencies(manifest: &toml::Value) -> BTreeSet<String> {
    let mut optional = BTreeSet::new();
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(deps) = manifest.get(table).and_then(toml::Value::as_table) {
            for (name, spec) in deps {
                if spec.get("optional").and_then(toml::Value::as_bool) == Some(true) {
                    optional.insert(name.clone());
                }
            }
        }
    }
    optional
}

/// Every name a feature touches, following feature-to-feature edges and
/// recording `dep:`/`crate/feature` activations by their base name.
fn feature_touches(
    start: &str,
    features: &toml::map::Map<String, toml::Value>,
) -> BTreeSet<String> {
    let mut touched = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![start.to_owned()];
    while let Some(name) = stack.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        touched.insert(name.clone());
        let Some(entries) = features.get(&name).and_then(toml::Value::as_array) else {
            continue;
        };
        for entry in entries.iter().filter_map(toml::Value::as_str) {
            let base = entry.strip_prefix("dep:").unwrap_or(entry);
            let base = base.split('/').next().unwrap_or(base);
            touched.insert(base.to_owned());
            if features.contains_key(base) {
                stack.push(base.to_owned());
            }
        }
    }
    touched
}

/// Default features that (transitively) enable an optional dependency or a
/// known capability. An empty result means optional capabilities are off.
fn default_feature_leaks(manifest: &toml::Value) -> Vec<String> {
    let Some(features) = manifest.get("features").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    let optional = optional_dependencies(manifest);
    let Some(default) = features.get("default").and_then(toml::Value::as_array) else {
        return Vec::new();
    };
    let mut leaks = Vec::new();
    for name in default.iter().filter_map(toml::Value::as_str) {
        let touched = feature_touches(name, features);
        if let Some(capability) = touched
            .iter()
            .find(|touched| optional.contains(*touched) || capability_named(touched))
        {
            leaks.push(format!("default feature `{name}` enables `{capability}`"));
        }
    }
    leaks
}

/// True when a manifest forbids unsafe code, either directly or by inheriting
/// a workspace lint that itself forbids it.
fn unsafe_forbidden(manifest: &toml::Value, workspace_forbids: bool) -> bool {
    let explicit = manifest
        .get("lints")
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_code"))
        .and_then(toml::Value::as_str)
        == Some("forbid");
    if explicit {
        return true;
    }
    let inherits = manifest
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(toml::Value::as_bool)
        == Some(true);
    inherits && workspace_forbids
}

fn workspace_forbids_unsafe(manifest: &toml::Value) -> bool {
    manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("lints"))
        .and_then(|lints| lints.get("rust"))
        .and_then(|rust| rust.get("unsafe_code"))
        .and_then(toml::Value::as_str)
        == Some("forbid")
}

/// First secret found in any rendered form, if any.
fn leaked_secret<'a>(rendered: &[String], secrets: &[&'a str]) -> Option<&'a str> {
    for text in rendered {
        for secret in secrets {
            if text.contains(secret) {
                return Some(secret);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn manifest(text: &str) -> toml::Value {
    toml::from_str::<toml::Value>(text)
        .unwrap_or_else(|error| panic!("valid TOML fixture: {error}"))
}

fn workspace_manifest(path: &Path) -> toml::Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    toml::from_str::<toml::Value>(&text)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn axvora_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI is nested in the AXVORA workspace"))
        .to_path_buf()
}

/// Renders every representation an error can be logged or serialized as.
///
/// Only the error itself is rendered: `Error::source()` is intentionally kept
/// for typed inspection and may carry driver details, so callers are required
/// not to log it. The public surface we test is Display, Debug and JSON.
fn render(error: &dyn std::error::Error) -> Vec<String> {
    let display = error.to_string();
    let debug = format!("{error:?}");
    let mut rendered = vec![display.clone(), debug.clone()];
    for value in [&display, &debug] {
        if let Ok(json) = serde_json::to_string(value) {
            rendered.push(json);
        }
    }
    rendered
}

fn configuration_error(source: &str, environment: &[(&str, &str)]) -> ConfigurationError {
    let environment = environment
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect::<BTreeMap<_, _>>();
    ApplicationConfig::parse_with_environment(source, &environment)
        .err()
        .unwrap_or_else(|| panic!("fixture must fail configuration parsing"))
}

struct SyntheticSource(&'static str);

impl fmt::Display for SyntheticSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl fmt::Debug for SyntheticSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for SyntheticSource {}

// ---------------------------------------------------------------------------
// Self-test: the detectors reject known-bad input
// ---------------------------------------------------------------------------

#[test]
fn guard_self_test() {
    // 1. A leaked secret is detected; a clean rendering is not.
    let leaked = vec!["error: connect failed: password=hunter2".to_owned()];
    assert_eq!(leaked_secret(&leaked, &["hunter2"]), Some("hunter2"));
    assert_eq!(
        leaked_secret(&["error: invalid configuration".to_owned()], &["hunter2"]),
        None
    );

    // 2. A default-enabled optional capability is rejected.
    let optional_default = manifest(
        "[dependencies]\nnet = { version = \"1\", optional = true }\n\
         [features]\ndefault = [\"sqlite\"]\nsqlite = [\"dep:net\"]\n",
    );
    assert!(!default_feature_leaks(&optional_default).is_empty());
    let capability_default = manifest(
        "[features]\ndefault = [\"postgres\"]\npostgres = [\"database\"]\ndatabase = []\n",
    );
    assert!(!default_feature_leaks(&capability_default).is_empty());
    assert!(default_feature_leaks(&manifest("[features]\ndefault = []\n")).is_empty());

    // 3. A missing `forbid(unsafe_code)` lint is rejected.
    assert!(!unsafe_forbidden(
        &manifest("[package]\nname = \"demo\"\n"),
        false
    ));
    assert!(unsafe_forbidden(
        &manifest("[lints.rust]\nunsafe_code = \"forbid\"\n"),
        false
    ));
    assert!(!unsafe_forbidden(
        &manifest("[lints]\nworkspace = true\n"),
        false
    ));
    assert!(unsafe_forbidden(
        &manifest("[lints]\nworkspace = true\n"),
        true
    ));
}

// ---------------------------------------------------------------------------
// Real checks
// ---------------------------------------------------------------------------

#[test]
fn errors_do_not_leak_secrets() {
    const PASSWORD: &str = "P@ssw0rd-iso-06-unique";
    const BEARER: &str = "Bearer iso06-bearer-7f3a9c";
    const USERINFO: &str = "iso06-user:Iso06UserInfo";
    const PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----ISO06KEYMATERIAL";
    let secrets = [PASSWORD, BEARER, USERINFO, PRIVATE_KEY];

    // The secret appears in the source, but a later TOML syntax error is what
    // fails: the parser must report position only, never the offending line.
    let invalid_toml = format!(
        "[application]\nname = \"demo\"\nenvironment = \"test\"\n\
         [databases.main]\nurl = \"postgres://{USERINFO}@localhost/db\"\n\
         token = \"{BEARER}\"\n[broken\n"
    );
    // A resolved secret plus an unrelated validation failure.
    let invalid_database = format!(
        "[application]\nname = \"demo\"\nenvironment = \"test\"\n\
         [databases.main]\nurl = \"postgres://user:{PASSWORD}@localhost/db\"\nmax_connections = 0\n"
    );
    let invalid_remote = format!(
        "[application]\nname = \"demo\"\nenvironment = \"test\"\n\
         [remote_services.orders]\nurl = \"https://example.test\"\ntoken = \"{BEARER}\"\n\
         timeout_seconds = 0\nmax_request_bytes = 1\nmax_response_bytes = 1\nmax_in_flight = 1\n"
    );
    // A private key used as a value that fails validation.
    let private_key = format!(
        "[application]\nname = \"demo\"\nenvironment = \"test\"\n\
         [remote_services.orders]\nurl = \"https://example.test\"\n\
         token = '''{PRIVATE_KEY}'''\ntimeout_seconds = 0\n\
         max_request_bytes = 1\nmax_response_bytes = 1\nmax_in_flight = 1\n"
    );

    let mut rendered = Vec::new();
    for source in [
        &invalid_toml,
        &invalid_database,
        &invalid_remote,
        &private_key,
    ] {
        let error = configuration_error(source, &[]);
        rendered.extend(render(&error));
        let host = HostError::from(error);
        rendered.extend(render(&host));
    }

    // Database errors keep their driver source for classification but redact
    // both Display and Debug.
    for error in [
        DatabaseError::Provider {
            driver: "postgres",
            operation: "connect",
            source: Box::new(SyntheticSource(PASSWORD)),
        },
        DatabaseError::CommitOutcomeUnknown {
            driver: "postgres",
            source: Box::new(SyntheticSource(BEARER)),
        },
    ] {
        rendered.extend(render(&error));
    }

    if let Some(secret) = leaked_secret(&rendered, &secrets) {
        let hits = rendered
            .iter()
            .filter(|text| text.contains(secret))
            .collect::<Vec<_>>();
        panic!("secret `{secret}` leaked into {hits:?}");
    }
}

#[test]
fn unsafe_code_is_forbidden_everywhere() {
    let root = axvora_root();
    let workspace = workspace_manifest(&root.join("Cargo.toml"));
    let workspace_forbids = workspace_forbids_unsafe(&workspace);
    assert!(workspace_forbids, "workspace lints must forbid unsafe_code");
    for member in ["apps/cli/Cargo.toml", "crates/axvora/Cargo.toml"] {
        let manifest = workspace_manifest(&root.join(member));
        assert!(
            unsafe_forbidden(&manifest, workspace_forbids),
            "{member} must forbid unsafe code directly or via workspace lints"
        );
    }
}

#[test]
fn optional_capabilities_are_off_by_default() {
    let root = axvora_root();
    for member in ["apps/cli/Cargo.toml", "crates/axvora/Cargo.toml"] {
        let manifest = workspace_manifest(&root.join(member));
        let leaks = default_feature_leaks(&manifest);
        assert!(
            leaks.is_empty(),
            "{member} enables capabilities by default: {leaks:?}"
        );
    }
}
