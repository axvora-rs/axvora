//! Additive project configuration commands.
//!
//! Every operation validates first, preserves existing TOML formatting, writes
//! atomically, and restores the configuration if a later write fails.

use std::{fs, path::Path, str::FromStr};

use axvora_db::{DatabaseConfig, DatabaseId};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value, value};

use crate::{
    cli::AddCommand,
    file_ops::{atomic_write, write_new_file},
    output::{Signal, human_status},
};

const PROVIDERS: [&str; 3] = ["sqlite", "postgres", "mysql"];

/// Marker after the generated module declaration.
const AUTH_MODULE_LINE: &str = "mod security; // axvora:auth";
/// Marker after the generated security-layer wiring.
const AUTH_SECURITY_LINE: &str =
    "    let builder = builder.security(security::layer()?); // axvora:auth-security";
/// Facade features this command owns. Removal only touches these names.
const AUTH_FEATURES: [&str; 5] = ["security", "auth-jwt", "auth-oidc-http", "session", "csrf"];
/// Builder line present in generated applications; providers are registered after it.
const DATABASE_PROVIDER_MARKER: &str = "let builder = AxvoraBuilder::new().configuration(config)?;";

pub(super) struct AuthOptions {
    pub(super) jwt: bool,
    pub(super) oidc: bool,
    pub(super) session: bool,
    pub(super) csrf: bool,
    pub(super) remove: bool,
}

pub(super) fn execute(command: AddCommand) -> Result<(), String> {
    match command {
        AddCommand::Auth {
            jwt,
            oidc,
            session,
            csrf,
            remove,
            file,
            manifest,
        } => {
            let message = add_auth(
                &file,
                &manifest,
                &AuthOptions {
                    jwt,
                    oidc,
                    session,
                    csrf,
                    remove,
                },
            )?;
            human_status(Signal::Success, &message);
            Ok(())
        }
        AddCommand::Database {
            name,
            provider,
            url,
            service,
            file,
            manifest,
        } => {
            let message = add_database(
                &file,
                &manifest,
                &name,
                provider.as_deref(),
                url.as_deref(),
                service.as_deref(),
            )?;
            human_status(Signal::Success, &message);
            Ok(())
        }
    }
}

fn add_auth(
    config_path: &Path,
    manifest_path: &Path,
    options: &AuthOptions,
) -> Result<String, String> {
    let config_source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    if !config_source.contains("${") {
        axvora_host::ApplicationConfig::parse(&config_source)
            .map_err(|error| format!("{}: {error}", config_path.display()))?;
    }

    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;

    let source_dir = manifest_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("src");
    let lib_path = source_dir.join("lib.rs");
    let security_path = source_dir.join("security.rs");
    let lib_source = fs::read_to_string(&lib_path)
        .map_err(|error| format!("{}: {error}", lib_path.display()))?;

    if options.remove {
        return remove_auth(
            manifest_path,
            &manifest_source,
            &mut manifest,
            &lib_path,
            &lib_source,
            &security_path,
        );
    }

    if lib_source.contains(AUTH_MODULE_LINE) || security_path.exists() {
        return Err(
            "authentication is already configured; run `axvora add auth --remove` first".to_owned(),
        );
    }

    let lib_output = wire_auth(&lib_source)?;
    let mut enabled = vec!["security"];
    if options.jwt {
        enabled.push("auth-jwt");
    }
    if options.oidc {
        enabled.push("auth-oidc-http");
    }
    if options.session {
        enabled.push("session");
    }
    if options.csrf {
        enabled.push("csrf");
    }
    for feature in &enabled {
        enable_feature(&mut manifest, feature)?;
    }
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    atomic_write(manifest_path, &manifest_output).map_err(|error| error.to_string())?;
    if let Err(error) = atomic_write(&lib_path, &lib_output) {
        return Err(restore(manifest_path, &manifest_source, error.to_string()));
    }
    if let Err(error) = write_new_file(&security_path, AUTH_MODULE) {
        let manifest_error = match atomic_write(manifest_path, &manifest_source) {
            Ok(()) => String::new(),
            Err(error) => format!("; failed to restore Cargo.toml: {error}"),
        };
        let lib_error = match atomic_write(&lib_path, &lib_source) {
            Ok(()) => String::new(),
            Err(error) => format!("; failed to restore src/lib.rs: {error}"),
        };
        return Err(format!("{error}{manifest_error}{lib_error}"));
    }

    Ok(format!(
        "Configured authentication and authorization ({}); protected routes now deny by default.",
        enabled.join(", ")
    ))
}

fn remove_auth(
    manifest_path: &Path,
    manifest_source: &str,
    manifest: &mut DocumentMut,
    lib_path: &Path,
    lib_source: &str,
    security_path: &Path,
) -> Result<String, String> {
    if !lib_source.contains(AUTH_MODULE_LINE) {
        return Err("authentication is not configured; nothing to remove".to_owned());
    }
    let lib_output = unwire_auth(lib_source)?;
    for feature in AUTH_FEATURES {
        disable_feature(manifest, feature)?;
    }
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    if security_path.exists() {
        crate::file_ops::ensure_regular_file(security_path)?;
    }
    if let Err(error) = atomic_write(manifest_path, &manifest_output) {
        return Err(error.to_string());
    }
    if let Err(error) = atomic_write(lib_path, &lib_output) {
        return Err(restore(manifest_path, manifest_source, error.to_string()));
    }
    if security_path.exists()
        && let Err(error) = fs::remove_file(security_path)
    {
        let manifest_error = match atomic_write(manifest_path, manifest_source) {
            Ok(()) => String::new(),
            Err(error) => format!("; failed to restore Cargo.toml: {error}"),
        };
        let lib_error = match atomic_write(lib_path, lib_source) {
            Ok(()) => String::new(),
            Err(error) => format!("; failed to restore src/lib.rs: {error}"),
        };
        return Err(format!(
            "{}: {error}{manifest_error}{lib_error}",
            security_path.display()
        ));
    }
    Ok("Removed authentication and authorization wiring and managed facade features.".to_owned())
}

fn restore(path: &Path, contents: &str, error: String) -> String {
    match atomic_write(path, contents) {
        Ok(()) => error,
        Err(restore_error) => format!(
            "{error}; failed to restore {}: {restore_error}",
            path.display()
        ),
    }
}

fn wire_auth(source: &str) -> Result<String, String> {
    if !source.contains("mod resources;") {
        return Err("src/lib.rs must declare `mod resources;` before adding auth".to_owned());
    }
    let configuration = "let builder = AxvoraBuilder::new().configuration(config)?;";
    if !source.contains(configuration) {
        return Err(
            "src/lib.rs must compose `AxvoraBuilder::new().configuration(config)?` before adding auth"
                .to_owned(),
        );
    }
    let wired = source.replacen(
        "mod resources;",
        &format!("mod resources;\n{AUTH_MODULE_LINE}"),
        1,
    );
    Ok(wired.replacen(
        configuration,
        &format!("{configuration}\n{AUTH_SECURITY_LINE}"),
        1,
    ))
}

fn unwire_auth(source: &str) -> Result<String, String> {
    let module = format!("\n{AUTH_MODULE_LINE}");
    let security = format!("\n{AUTH_SECURITY_LINE}");
    if !source.contains(&module) && !source.contains(&security) {
        return Err("src/lib.rs has no generated auth wiring".to_owned());
    }
    Ok(source.replace(&module, "").replace(&security, ""))
}

fn enable_feature(document: &mut DocumentMut, feature: &str) -> Result<(), String> {
    let dependencies = document
        .get_mut("dependencies")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml must contain a [dependencies] table".to_owned())?;
    let dependency = dependencies
        .get_mut("axvora")
        .ok_or_else(|| "Cargo.toml must declare an `axvora` dependency".to_owned())?;
    match dependency {
        Item::Value(Value::InlineTable(table)) => {
            if !table.contains_key("features") {
                table.insert("features", Value::Array(Array::new()));
            }
            let features = table
                .get_mut("features")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "axvora dependency features must be an array".to_owned())?;
            push_feature(features, feature);
        }
        Item::Table(table) => {
            if !table.contains_key("features") {
                table.insert("features", value(Array::new()));
            }
            let features = table
                .get_mut("features")
                .and_then(Item::as_array_mut)
                .ok_or_else(|| "axvora dependency features must be an array".to_owned())?;
            push_feature(features, feature);
        }
        Item::Value(Value::String(version)) => {
            let version = version.clone();
            let mut table = InlineTable::new();
            table.insert("version", Value::String(version));
            let mut features = Array::new();
            features.push(feature);
            table.insert("features", Value::Array(features));
            *dependency = Item::Value(Value::InlineTable(table));
        }
        _ => {
            return Err("unsupported axvora dependency form in Cargo.toml".to_owned());
        }
    }
    Ok(())
}

fn disable_feature(document: &mut DocumentMut, feature: &str) -> Result<(), String> {
    let Some(dependencies) = document
        .get_mut("dependencies")
        .and_then(Item::as_table_mut)
    else {
        return Ok(());
    };
    let Some(dependency) = dependencies.get_mut("axvora") else {
        return Ok(());
    };
    let features = match dependency {
        Item::Value(Value::InlineTable(table)) => {
            table.get_mut("features").and_then(Value::as_array_mut)
        }
        Item::Table(table) => table.get_mut("features").and_then(Item::as_array_mut),
        _ => None,
    };
    let Some(features) = features else {
        return Ok(());
    };
    let position = features
        .iter()
        .position(|candidate| candidate.as_str() == Some(feature));
    if let Some(index) = position {
        features.remove(index);
    }
    Ok(())
}

fn push_feature(features: &mut Array, feature: &str) {
    if !features
        .iter()
        .any(|candidate| candidate.as_str() == Some(feature))
    {
        features.push(feature);
    }
}

const AUTH_MODULE: &str = r#"//! Authentication and authorization wiring generated by `axvora add auth`.
//!
//! Requests are denied by default. Add explicit request policies to `Policy`
//! before relying on protected routes. API keys are read from `AXVORA_API_KEY`
//! and only their digest is retained in memory.

use std::sync::Arc;

use axvora::{
    auth::{ApiKeyAuthenticator, AuthError, AuthenticationMethod, Principal, TokenVerifier},
    authz::Outcome,
    security::{RequestAuthorizer, RequestContext, RequestInfo, SecurityLayer},
};

/// Verifies opaque bearer API keys registered by the application.
struct ApiKeys(ApiKeyAuthenticator);

impl TokenVerifier for ApiKeys {
    fn verify(&self, token: &str) -> Result<Principal, AuthError> {
        self.0.authenticate(token)
    }
}

/// Denies every request until an application policy is added.
struct Policy;

impl RequestAuthorizer for Policy {
    fn authorize(&self, _context: &RequestContext, _request: &RequestInfo<'_>) -> Outcome {
        Outcome::deny("no request policy is configured")
    }
}

pub(super) fn layer() -> Result<Arc<SecurityLayer>, Box<dyn std::error::Error>> {
    let key = std::env::var("AXVORA_API_KEY")?;
    let mut keys = ApiKeyAuthenticator::new();
    keys.insert(
        key,
        Principal::authenticated("operator", AuthenticationMethod::ApiKey),
    )?;
    Ok(Arc::new(SecurityLayer::new(
        Arc::new(ApiKeys(keys)),
        Arc::new(Policy),
    )))
}
"#;

fn add_database(
    config_path: &Path,
    manifest_path: &Path,
    name: &str,
    provider: Option<&str>,
    url: Option<&str>,
    service: Option<&str>,
) -> Result<String, String> {
    let id = DatabaseId::new(name)
        .map_err(|error| format!("invalid database name `{name}`: {error}"))?;
    let url = url
        .map(str::to_owned)
        .unwrap_or_else(|| "sqlite://workbench.db?mode=rwc".to_owned());
    let provider = resolve_provider(&id, &url, provider)?;

    let config_source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let mut config = DocumentMut::from_str(&config_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    if config
        .get("databases")
        .and_then(Item::as_table)
        .is_some_and(|databases| databases.contains_key(name))
    {
        return Err(format!("database `{name}` is already configured"));
    }
    if !config.as_table().contains_key("databases") {
        config["databases"] = Item::Table(Table::new());
    }
    let databases = config["databases"]
        .as_table_mut()
        .ok_or_else(|| "[databases] must be a table".to_owned())?;
    let mut database = Table::new();
    database.insert("url", value(url.clone()));
    databases.insert(name, Item::Table(database));

    let attached = attach_database(&mut config, name, service)?;
    let config_output = config.to_string();
    if !config_output.contains("${") {
        axvora_host::ApplicationConfig::parse(&config_output)
            .map_err(|error| format!("resulting axvora.toml is invalid: {error}"))?;
    }

    let manifest_source = fs::read_to_string(manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let mut manifest = DocumentMut::from_str(&manifest_source)
        .map_err(|error| format!("{}: invalid TOML: {error}", manifest_path.display()))?;
    enable_feature(&mut manifest, &format!("{provider}-migrations"))?;
    let manifest_output = manifest.to_string();
    toml::from_str::<toml::Value>(&manifest_output)
        .map_err(|error| format!("resulting Cargo.toml is invalid: {error}"))?;

    let source_path = manifest_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("src")
        .join("lib.rs");
    let source_original = fs::read_to_string(&source_path).ok();
    let source_output = match source_original.as_deref() {
        Some(source) => Some(wire_database_provider(source, &provider)?),
        None => None,
    };

    atomic_write(config_path, &config_output).map_err(|error| error.to_string())?;
    if let Err(error) = atomic_write(manifest_path, &manifest_output) {
        let restore = atomic_write(config_path, &config_source);
        return Err(match restore {
            Ok(()) => error.to_string(),
            Err(restore_error) => {
                format!("{error}; failed to restore axvora.toml: {restore_error}")
            }
        });
    }
    if let (Some(original), Some(output)) = (source_original.as_deref(), source_output.as_deref())
        && output != original
        && let Err(error) = atomic_write(&source_path, output)
    {
        let manifest_restore = atomic_write(manifest_path, &manifest_source);
        let config_restore = atomic_write(config_path, &config_source);
        return Err(format!(
            "{error}; source rollback: {}, config rollback: {}",
            if manifest_restore.is_ok() {
                "ok"
            } else {
                "failed"
            },
            if config_restore.is_ok() {
                "ok"
            } else {
                "failed"
            }
        ));
    }

    Ok(match attached {
        Some(service) => format!(
            "Configured database `{name}` ({provider}) and attached it to service `{service}`."
        ),
        None => format!(
            "Configured database `{name}` ({provider}); no single enabled service was selected."
        ),
    })
}

/// Registers the matching provider in the generated application source.
///
/// Configuration alone is not enough: the host refuses a configured database
/// with no registered provider. Returns the source unchanged when a provider
/// is already registered.
fn wire_database_provider(source: &str, provider: &str) -> Result<String, String> {
    if source.contains("register_database_provider") {
        return Ok(source.to_owned());
    }
    let (module, type_name) = match provider {
        "sqlite" => ("sqlite", "SqliteProvider"),
        "postgres" => ("postgres", "PostgresProvider"),
        "mysql" => ("mysql", "MySqlProvider"),
        other => return Err(format!("unsupported provider `{other}`")),
    };
    if !source.contains(DATABASE_PROVIDER_MARKER) {
        return Err(
            "could not locate the AXVORA builder in src/lib.rs; register the database provider manually"
                .to_owned(),
        );
    }

    let mut output = source.replacen(
        DATABASE_PROVIDER_MARKER,
        &format!(
            "{DATABASE_PROVIDER_MARKER}\n    let builder = builder.register_database_provider(database::{module}::{type_name})?;"
        ),
        1,
    );
    if output.contains("use axvora::{") && !output.contains("use axvora::{database") {
        output = output.replacen("use axvora::{", "use axvora::{database, ", 1);
    } else if !output.contains("use axvora_db as database;") {
        return Err(
            "could not locate the facade import in src/lib.rs; add `database` to the axvora import"
                .to_owned(),
        );
    }
    Ok(output)
}

fn resolve_provider(id: &DatabaseId, url: &str, provider: Option<&str>) -> Result<String, String> {
    if let Some(provider) = provider
        && !PROVIDERS.contains(&provider)
    {
        return Err(format!(
            "unsupported provider `{provider}`; expected one of {}",
            PROVIDERS.join(", ")
        ));
    }
    if url.contains("${") {
        return provider.map(str::to_owned).ok_or_else(|| {
            "an explicit --provider is required when the database URL is an environment reference"
                .to_owned()
        });
    }
    let config = DatabaseConfig::new(id.clone(), url)
        .map_err(|error| format!("invalid database URL: {error}"))?;
    let detected = config
        .provider_id()
        .map_err(|error| format!("unsupported database URL: {error}"))?
        .to_owned();
    if !PROVIDERS.contains(&detected.as_str()) {
        return Err(format!(
            "provider `{detected}` has no AXVORA facade feature; expected one of {}",
            PROVIDERS.join(", ")
        ));
    }
    if let Some(provider) = provider
        && provider != detected
    {
        return Err(format!(
            "provider `{provider}` does not match the URL scheme (`{detected}`)"
        ));
    }
    Ok(detected)
}

fn attach_database(
    document: &mut DocumentMut,
    name: &str,
    service: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(services) = document.get_mut("services").and_then(Item::as_table_mut) else {
        return Ok(None);
    };
    let target = match service {
        Some(service) => {
            if !services.contains_key(service) {
                return Err(format!("unknown service `{service}`"));
            }
            Some(service.to_owned())
        }
        None => {
            let enabled = services
                .iter()
                .filter(|(_, item)| {
                    item.as_table()
                        .and_then(|table| table.get("enabled"))
                        .and_then(Item::as_bool)
                        .unwrap_or(true)
                })
                .map(|(name, _)| name)
                .collect::<Vec<_>>();
            (enabled.len() == 1).then(|| enabled[0].to_owned())
        }
    };
    let Some(target) = target else {
        return Ok(None);
    };
    let settings = services
        .get_mut(&target)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("service `{target}` must be a table"))?;
    if !settings.contains_key("databases") {
        settings.insert("databases", value(Array::new()));
    }
    let databases = settings
        .get_mut("databases")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| format!("service `{target}` databases must be an array"))?;
    if !databases.iter().any(|value| value.as_str() == Some(name)) {
        databases.push(name);
    }
    Ok(Some(target))
}

#[cfg(test)]
mod tests;
