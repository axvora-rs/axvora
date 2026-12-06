use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use axvora_core::ServiceDescriptor;
use axvora_db::DatabaseConfig;
use axvora_host::ApplicationConfig;
use toml_edit::{Array, DocumentMut, Item, Table, value};

pub(super) fn extract_service(
    workspace_root: &Path,
    name: &str,
    output: &Path,
    confirm: bool,
) -> Result<String, String> {
    super::validate_service_name(name)?;
    let workspace_root = workspace_root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", workspace_root.display()))?;
    let service_root = workspace_root.join("services");
    ensure_directory(&service_root)?;
    let service_directory = service_root.join(name);
    ensure_directory(&service_directory)?;
    let descriptor_path = service_directory.join("service.toml");
    ensure_regular_file(&descriptor_path)?;
    let descriptor_source = fs::read_to_string(&descriptor_path)
        .map_err(|error| format!("{}: {error}", descriptor_path.display()))?;
    let descriptor: ServiceDescriptor = toml::from_str(&descriptor_source)
        .map_err(|error| format!("{}: {error}", descriptor_path.display()))?;
    if descriptor.id.as_str() != name {
        return Err(format!(
            "service manifest identifier `{}` does not match directory `{name}`",
            descriptor.id
        ));
    }
    if !descriptor.dependencies.is_empty() {
        let dependencies = descriptor
            .dependencies
            .iter()
            .map(|dependency| dependency.service.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "cannot extract `{name}` with in-process service dependencies ({dependencies}); add explicit remote adapters first"
        ));
    }
    if !descriptor.required_capabilities.is_empty() || !descriptor.optional_capabilities.is_empty()
    {
        return Err(format!(
            "cannot extract `{name}` with declared host capabilities; add standalone providers first"
        ));
    }
    if descriptor.routes.is_empty() {
        return Err(format!(
            "cannot extract `{name}` as an HTTP service because its manifest declares no routes"
        ));
    }

    validate_service_tree(&service_directory)?;
    let library_path = service_directory.join("src/lib.rs");
    ensure_regular_file(&library_path)?;
    let library_source = fs::read_to_string(&library_path)
        .map_err(|error| format!("{}: {error}", library_path.display()))?;
    let service_type = service_struct_name(name);
    for required in [
        format!("pub struct {service_type}"),
        format!("impl Service for {service_type}"),
        format!("impl HttpService for {service_type}"),
    ] {
        if !library_source.contains(&required) {
            return Err(format!(
                "cannot generate a standalone launcher for `{name}`: `src/lib.rs` must expose the `{service_type}` HTTP service"
            ));
        }
    }

    let service_manifest_path = service_directory.join("Cargo.toml");
    ensure_regular_file(&service_manifest_path)?;
    let service_manifest_source = fs::read_to_string(&service_manifest_path)
        .map_err(|error| format!("{}: {error}", service_manifest_path.display()))?;
    let service_manifest: toml::Value = toml::from_str(&service_manifest_source)
        .map_err(|error| format!("{}: {error}", service_manifest_path.display()))?;
    let facade_path = crate::project::local_framework_root()?.join("crates/axvora");
    let declared_features =
        validate_service_cargo_manifest(&service_manifest, name, &service_directory, &facade_path)?;

    let workspace_manifest_path = workspace_root.join("Cargo.toml");
    ensure_regular_file(&workspace_manifest_path)?;
    let workspace_manifest_source = fs::read_to_string(&workspace_manifest_path)
        .map_err(|error| format!("{}: {error}", workspace_manifest_path.display()))?;
    let workspace_manifest: toml::Value = toml::from_str(&workspace_manifest_source)
        .map_err(|error| format!("{}: {error}", workspace_manifest_path.display()))?;
    let workspace_package = workspace_manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .ok_or_else(|| "workspace has no [workspace.package] metadata".to_owned())?;
    let edition = required_string(workspace_package, "edition")?;
    let license = required_string(workspace_package, "license")?;
    let rust_version = required_string(workspace_package, "rust-version")?;
    let async_trait_version = workspace_manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(|dependencies| dependencies.get("async-trait"))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| "workspace dependency `async-trait` must be a version string".to_owned())?;

    let config_path = workspace_root.join("axvora.toml");
    ensure_regular_file(&config_path)?;
    let config_source = fs::read_to_string(&config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let environment = placeholder_environment(&config_source);
    let config = ApplicationConfig::parse_with_environment(&config_source, &environment)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let mut database_names = config
        .services
        .get(name)
        .map(|settings| settings.databases.iter().cloned().collect::<BTreeSet<_>>())
        .unwrap_or_default();
    for dependency in &descriptor.databases {
        match config
            .databases
            .iter()
            .find(|database| database.id.as_str() == dependency.database)
        {
            Some(_) => {
                database_names.insert(dependency.database.clone());
            }
            None if dependency.optional => {}
            None => {
                return Err(format!(
                    "service `{name}` requires unconfigured database `{}`",
                    dependency.database
                ));
            }
        }
    }
    let databases = database_names
        .iter()
        .map(|database_name| {
            config
                .databases
                .iter()
                .find(|database| database.id.as_str() == database_name)
                .ok_or_else(|| {
                    format!(
                        "service `{name}` references unconfigured database `{database_name}`"
                    )
                })
                .and_then(|database| {
                    let provider = database.provider_id().map_err(|_| {
                        format!(
                            "database `{database_name}` needs an explicit `driver` because its URL provider cannot be inferred safely"
                        )
                    })?;
                    if !matches!(provider, "sqlite" | "postgres" | "mysql" | "mariadb") {
                        return Err(format!(
                            "database provider `{provider}` for `{database_name}` has no standalone SQL feature"
                        ));
                    }
                    Ok(database)
                })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let output_name = output
        .file_name()
        .ok_or_else(|| "output path must name a new directory".to_owned())?;
    let output_parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()
        .map_err(|error| format!("{}: {error}", output.display()))?;
    let destination = output_parent.join(output_name);
    if destination.starts_with(&workspace_root) {
        return Err("extracted projects must be outside the AXVORA workspace".into());
    }
    match fs::symlink_metadata(&destination) {
        Ok(_) => {
            return Err(format!(
                "output path already exists: {}",
                destination.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", destination.display())),
    }

    let mut features = declared_features;
    features.extend(
        databases
            .iter()
            .map(|database| database.provider_id().unwrap_or(""))
            .map(|provider| {
                if provider == "mariadb" {
                    "mysql".to_owned()
                } else {
                    provider.to_owned()
                }
            }),
    );
    let feature_clause = if features.is_empty() {
        String::new()
    } else {
        format!(
            ", features = [{}]",
            features
                .iter()
                .map(|feature| format!("{feature:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let package_name = format!("axvora-service-{name}");
    let crate_name = package_name.replace('-', "_");
    let manifest = format!(
        "[package]\nname = {package_name:?}\nversion = {}\nedition = {}\nlicense = {}\nrust-version = {}\n\n[dependencies]\nasync-trait = {async_trait_version:?}\naxvora = {{ path = {:?}{feature_clause} }}\ntokio = {{ version = \"1\", features = [\"macros\", \"rt-multi-thread\"] }}\n\n[[bin]]\nname = \"axvora-extracted\"\npath = \"src/bin/axvora-extracted.rs\"\n\n[lints.rust]\nunsafe_code = \"forbid\"\n",
        toml_string(descriptor.version.clone()),
        toml_string(edition),
        toml_string(license),
        toml_string(rust_version),
        facade_path.to_string_lossy()
    );
    let application_config = standalone_config(name, &databases)?;
    let launcher = format!(
        "use axvora::AxvoraBuilder;\nuse {crate_name}::{{{service_type}}};\n\n#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {{\n    let source = std::fs::read_to_string(\"axvora.toml\")?;\n    let config = axvora::ApplicationConfig::parse(&source)?;\n    AxvoraBuilder::new()\n        .configuration(config)?\n        .register_http({service_type}::default())\n        .build()?\n        .run()\n        .await?;\n    Ok(())\n}}\n"
    );
    let extraction_readme = extraction_readme(name, &databases);
    let plan = format!(
        "extraction plan for `{name}`: copy {} to {}; preserve source files and migrations; generate a standalone HTTP launcher; database URLs are replaced with environment references. No workspace or source configuration will change. Run with `--confirm` after reviewing data ownership and routing cutover.",
        service_directory.display(),
        destination.display()
    );
    if !confirm {
        return Ok(plan);
    }

    fs::create_dir(&destination).map_err(|error| format!("{}: {error}", destination.display()))?;
    let result = (|| {
        copy_service_tree(&service_directory, &destination)?;
        write_new_file(&destination.join("Cargo.toml"), &manifest)?;
        write_new_file(&destination.join("axvora.toml"), &application_config)?;
        write_new_file(&destination.join("EXTRACTION.md"), &extraction_readme)?;
        let launcher_dir = destination.join("src/bin");
        fs::create_dir_all(&launcher_dir)
            .map_err(|error| format!("{}: {error}", launcher_dir.display()))?;
        write_new_file(&launcher_dir.join("axvora-extracted.rs"), &launcher)?;
        Ok::<(), String>(())
    })();
    if let Err(error) = result {
        fs::remove_dir_all(&destination).map_err(|cleanup| {
            format!("extraction failed: {error}; output cleanup failed: {cleanup}")
        })?;
        return Err(format!("extraction failed: {error}"));
    }
    Ok(format!("extracted `{name}` to {}", destination.display()))
}

fn validate_service_cargo_manifest(
    manifest: &toml::Value,
    name: &str,
    service_directory: &Path,
    facade_path: &Path,
) -> Result<BTreeSet<String>, String> {
    let package_name = manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str);
    if package_name != Some(format!("axvora-service-{name}").as_str()) {
        return Err(format!(
            "service `{name}` package must be named `axvora-service-{name}`"
        ));
    }
    let dependencies = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "service Cargo.toml must define [dependencies]".to_owned())?;
    if dependencies.len() != 2
        || !dependencies.contains_key("async-trait")
        || !dependencies.contains_key("axvora")
        || manifest.get("dev-dependencies").is_some()
        || manifest.get("build-dependencies").is_some()
        || manifest.get("features").is_some()
        || manifest.get("target").is_some()
        || manifest.get("bin").is_some()
        || manifest.get("example").is_some()
        || manifest.get("test").is_some()
        || manifest.get("bench").is_some()
    {
        return Err(format!(
            "service `{name}` uses Cargo targets or dependencies outside the supported scaffold contract; resolve them before extraction"
        ));
    }
    let axvora_table = dependencies["axvora"]
        .as_table()
        .ok_or_else(|| "service `axvora` dependency must specify a local path".to_owned())?;
    let source_path = axvora_table
        .get("path")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| "service `axvora` dependency must specify a local path".to_owned())?;
    let source_path = service_directory
        .join(source_path)
        .canonicalize()
        .map_err(|error| format!("service `axvora` dependency path is invalid: {error}"))?;
    let facade_path = facade_path
        .canonicalize()
        .map_err(|error| format!("AXVORA facade path is invalid: {error}"))?;
    if source_path != facade_path {
        return Err("service `axvora` dependency must target the public facade crate".into());
    }

    let mut features = BTreeSet::new();
    if let Some(feature_values) = axvora_table.get("features") {
        let feature_values = feature_values
            .as_array()
            .ok_or_else(|| "`axvora` dependency features must be an array".to_owned())?;
        for feature in feature_values {
            let feature = feature
                .as_str()
                .ok_or_else(|| "`axvora` dependency features must be strings".to_owned())?;
            features.insert(feature.to_owned());
        }
    }
    let facade_manifest_path = facade_path.join("Cargo.toml");
    let facade_manifest_source = fs::read_to_string(&facade_manifest_path)
        .map_err(|error| format!("{}: {error}", facade_manifest_path.display()))?;
    let facade_manifest: toml::Value = toml::from_str(&facade_manifest_source)
        .map_err(|error| format!("{}: {error}", facade_manifest_path.display()))?;
    let available_features = facade_manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "AXVORA facade has no feature catalog".to_owned())?;
    if let Some(feature) = features
        .iter()
        .find(|feature| !available_features.contains_key(feature.as_str()))
    {
        return Err(format!(
            "service `{name}` requests unknown AXVORA facade feature `{feature}`"
        ));
    }
    Ok(features)
}

fn standalone_config(name: &str, databases: &[&DatabaseConfig]) -> Result<String, String> {
    let mut document = DocumentMut::new();
    let mut application = Table::new();
    application.insert("name", value(name));
    application.insert("environment", value("development"));
    document["application"] = Item::Table(application);

    let mut settings = Table::new();
    settings.insert("enabled", value(true));
    if !databases.is_empty() {
        let mut database_names = Array::new();
        for database in databases {
            database_names.push(database.id.as_str());
        }
        settings.insert("databases", value(database_names));
    }
    let mut services = Table::new();
    services.insert(name, Item::Table(settings));
    document["services"] = Item::Table(services);

    if !databases.is_empty() {
        let mut configured_databases = Table::new();
        for database in databases {
            let provider = database
                .provider_id()
                .map_err(|_| format!("database `{}` needs an explicit driver", database.id))?;
            let driver = if provider == "mariadb" {
                "mysql"
            } else {
                provider
            };
            let mut settings = Table::new();
            settings.insert("driver", value(driver));
            let variable = database_environment_name(name, database.id.as_str());
            settings.insert("url", value(format!("${{{variable}}}")));
            settings.insert(
                "tls_mode",
                value(
                    serde_json::to_string(&database.tls_mode)
                        .map_err(|error| error.to_string())?
                        .trim_matches('"'),
                ),
            );
            settings.insert(
                "max_connections",
                value(i64::from(database.max_connections)),
            );
            settings.insert(
                "acquire_timeout_seconds",
                value(
                    i64::try_from(database.acquire_timeout_seconds).map_err(|_| {
                        format!("database `{}` timeout exceeds supported range", database.id)
                    })?,
                ),
            );
            configured_databases.insert(database.id.as_str(), Item::Table(settings));
        }
        document["databases"] = Item::Table(configured_databases);
    }
    Ok(document.to_string())
}

fn extraction_readme(name: &str, databases: &[&DatabaseConfig]) -> String {
    let mut readme = format!(
        "# Extracted {name} service\n\nRun the service with `cargo run --bin axvora-extracted`. This project depends on the local AXVORA checkout until the public facade is published.\n\nThe source service and the monolith remain untouched. Review ownership before switching traffic: service-to-service dependencies and host capabilities are rejected by the extractor. Database URLs are never copied; configure these environment variables for the extracted process:\n"
    );
    if databases.is_empty() {
        readme.push_str("\n- No database dependencies were declared.\n");
    } else {
        for database in databases {
            readme.push_str(&format!(
                "\n- `{}`: `{}`\n",
                database.id,
                database_environment_name(name, database.id.as_str())
            ));
        }
    }
    readme.push_str(
        "\nThe extractor copies service files, including migrations, but does not migrate database contents, change monolith activation, or route traffic. Complete and verify those steps manually before decommissioning the embedded instance.\n",
    );
    readme
}

fn database_environment_name(service: &str, database: &str) -> String {
    let normalize = |value: &str| {
        value
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() {
                    (byte as char).to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    };
    format!(
        "AXVORA_{}_{}_DATABASE_URL",
        normalize(service),
        normalize(database)
    )
}

fn placeholder_environment(source: &str) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("${") {
        let reference = &remaining[start + 2..];
        let Some(end) = reference.find('}') else {
            break;
        };
        variables.insert(
            reference[..end].to_owned(),
            "axvora-extraction-placeholder://unset".to_owned(),
        );
        remaining = &reference[end + 1..];
    }
    variables
}

fn copy_service_tree(source: &Path, destination: &Path) -> Result<(), String> {
    let entries = fs::read_dir(source).map_err(|error| format!("{}: {error}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let source_path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "target" | ".git" | "Cargo.toml" | "Cargo.lock"
        ) {
            continue;
        }
        let destination_path = destination.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", source_path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "refusing symlinked service entry: {}",
                source_path.display()
            ));
        }
        if file_type.is_dir() {
            fs::create_dir(&destination_path)
                .map_err(|error| format!("{}: {error}", destination_path.display()))?;
            copy_service_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            if is_sensitive_path(&source_path) {
                return Err(format!(
                    "refusing to copy credential or private-key file: {}",
                    source_path.display()
                ));
            }
            fs::copy(&source_path, &destination_path).map_err(|error| {
                format!(
                    "{} -> {}: {error}",
                    source_path.display(),
                    destination_path.display()
                )
            })?;
        } else {
            return Err(format!(
                "refusing unsupported service entry: {}",
                source_path.display()
            ));
        }
    }
    Ok(())
}

fn validate_service_tree(directory: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(
            name.as_ref(),
            "target" | ".git" | "Cargo.toml" | "Cargo.lock"
        ) {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "refusing symlinked service entry: {}",
                path.display()
            ));
        }
        if file_type.is_dir() {
            validate_service_tree(&path)?;
        } else if file_type.is_file() && is_sensitive_path(&path) {
            return Err(format!(
                "service contains a credential or private-key file that must be provisioned separately: {}",
                path.display()
            ));
        } else if !file_type.is_file() {
            return Err(format!(
                "refusing unsupported service entry: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn is_sensitive_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || matches!(extension.as_str(), "key" | "pem" | "p12" | "pfx")
}

fn service_struct_name(name: &str) -> String {
    let mut result = String::new();
    for segment in name.split('-') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            result.push(first.to_ascii_uppercase());
            result.extend(chars);
        }
    }
    format!("{result}Service")
}

fn required_string(table: &toml::Value, key: &str) -> Result<String, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("workspace setting `{key}` must be a string"))
}

fn toml_string(value: String) -> String {
    toml::Value::String(value).to_string()
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("refusing unsafe directory: {}", path.display()));
    }
    Ok(())
}

fn ensure_regular_file(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("refusing unsafe file path: {}", path.display()));
    }
    Ok(())
}

fn write_new_file(path: &Path, content: &str) -> Result<(), String> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    use std::io::Write;
    file.write_all(content.as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::extract_service;

    fn workspace(descriptor: &str, configuration: &str) -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let source_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap_or_else(|| panic!("CLI manifest must be in the AXVORA workspace"));
        fs::write(
            directory.path().join("Cargo.toml"),
            "[workspace]\nresolver = '3'\nmembers = []\n[workspace.package]\nversion = '0.1.0'\nedition = '2024'\nlicense = 'Apache-2.0'\nrust-version = '1.94'\n[workspace.dependencies]\nasync-trait = '0.1'\n",
        )
        .unwrap_or_else(|error| panic!("write workspace manifest: {error}"));
        fs::write(directory.path().join("axvora.toml"), configuration)
            .unwrap_or_else(|error| panic!("write app configuration: {error}"));
        let service = directory.path().join("services/catalog");
        fs::create_dir_all(service.join("src"))
            .unwrap_or_else(|error| panic!("create service source: {error}"));
        let service_manifest = format!(
            "[package]\nname = 'axvora-service-catalog'\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\nrust-version.workspace = true\n[dependencies]\nasync-trait.workspace = true\naxvora = {{ path = {:?} }}\n[lints]\nworkspace = true\n",
            source_root.join("crates/axvora").to_string_lossy()
        );
        fs::write(service.join("Cargo.toml"), service_manifest)
            .unwrap_or_else(|error| panic!("write service Cargo manifest: {error}"));
        fs::write(service.join("service.toml"), descriptor)
            .unwrap_or_else(|error| panic!("write service descriptor: {error}"));
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/service-lib.rs"),
            service.join("src/lib.rs"),
        )
        .unwrap_or_else(|error| panic!("copy fixture service source: {error}"));
        directory
    }

    #[test]
    fn default_action_is_a_plan_and_confirmed_extraction_preserves_the_source() {
        let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let source = workspace(
            include_str!("../tests/fixtures/service.toml"),
            "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
        );
        let output = output_parent.path().join("catalog-extracted");
        let plan = extract_service(source.path(), "catalog", &output, false)
            .unwrap_or_else(|error| panic!("plan should succeed: {error}"));
        assert!(plan.contains("No workspace or source configuration will change"));
        assert!(!output.exists());

        let source_before = fs::read(source.path().join("services/catalog/src/lib.rs"))
            .unwrap_or_else(|error| panic!("read service source: {error}"));
        let result = extract_service(source.path(), "catalog", &output, true)
            .unwrap_or_else(|error| panic!("extraction should succeed: {error}"));
        assert!(result.contains("extracted `catalog`"));
        assert!(output.join("Cargo.toml").is_file());
        assert!(output.join("axvora.toml").is_file());
        assert!(output.join("service.toml").is_file());
        assert!(output.join("src/lib.rs").is_file());
        assert!(output.join("src/bin/axvora-extracted.rs").is_file());
        assert_eq!(
            fs::read(source.path().join("services/catalog/src/lib.rs"))
                .unwrap_or_else(|error| panic!("read original service source: {error}")),
            source_before
        );
    }

    #[test]
    fn refuses_existing_outputs_and_services_with_local_dependencies() {
        let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let source = workspace(
            include_str!("../tests/fixtures/service.toml"),
            "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
        );
        let existing = output_parent.path().join("existing");
        fs::create_dir(&existing).unwrap_or_else(|error| panic!("create output: {error}"));
        assert!(extract_service(source.path(), "catalog", &existing, true).is_err());

        let dependent = workspace(
            "id = 'catalog'\nversion = '0.1.0'\ndependencies = [{ service = 'orders', optional = false }]\nrequired_capabilities = []\noptional_capabilities = []\ndatabases = []\n[[routes]]\nmethod = 'GET'\npath = '/catalog'\n",
            "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
        );
        let output = output_parent.path().join("blocked");
        let result = extract_service(dependent.path(), "catalog", &output, true);
        assert!(result.is_err());
        assert!(!output.exists());
    }

    #[test]
    fn extraction_rewrites_database_urls_to_secret_environment_references() {
        let source = workspace(
            include_str!("../tests/fixtures/service.toml"),
            "[application]\nname = 'shop'\nenvironment = 'test'\n[services.catalog]\nenabled = true\ndatabases = ['users']\n[databases.users]\ndriver = 'postgres'\nurl = 'postgres://private-user:must-not-copy@example.test/users'\nmax_connections = 7\n",
        );
        let output_parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let output = output_parent.path().join("catalog-extracted");
        extract_service(source.path(), "catalog", &output, true)
            .unwrap_or_else(|error| panic!("database extraction should succeed: {error}"));

        let config = fs::read_to_string(output.join("axvora.toml"))
            .unwrap_or_else(|error| panic!("read extracted config: {error}"));
        let cargo = fs::read_to_string(output.join("Cargo.toml"))
            .unwrap_or_else(|error| panic!("read extracted manifest: {error}"));
        let manifest: toml::Value = toml::from_str(&cargo)
            .unwrap_or_else(|error| panic!("parse extracted manifest: {error}"));
        let readme = fs::read_to_string(output.join("EXTRACTION.md"))
            .unwrap_or_else(|error| panic!("read extraction notes: {error}"));
        assert!(config.contains("${AXVORA_CATALOG_USERS_DATABASE_URL}"));
        assert!(config.contains("max_connections = 7"));
        assert!(cargo.contains("features = [\"postgres\"]"));
        assert!(
            manifest
                .get("dependencies")
                .and_then(|dependencies| dependencies.get("axvora"))
                .and_then(|axvora| axvora.get("features"))
                .is_some()
        );
        assert!(readme.contains("AXVORA_CATALOG_USERS_DATABASE_URL"));
        for contents in [&config, &cargo, &readme] {
            assert!(!contents.contains("private-user"));
            assert!(!contents.contains("must-not-copy"));
        }
    }
}
