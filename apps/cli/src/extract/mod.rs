use std::{collections::BTreeSet, fs, path::Path};

use axvora_core::ServiceDescriptor;
use axvora_host::ApplicationConfig;

use super::file_ops::{
    create_output_directory, ensure_regular_file, remove_created_directory, write_new_file,
};

pub(super) fn extract_service(
    workspace_root: &Path,
    name: &str,
    output: &Path,
    confirm: bool,
) -> Result<String, String> {
    super::service::validate_service_name(name)?;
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
        "use axvora::AxvoraBuilder;\nuse {crate_name}::{{{service_type}}};\n\n#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {{\n    let source = std::fs::read_to_string(\"axvora.toml\")?;\n    let config = axvora::ApplicationConfig::parse(&source)?;\n    let mut host = AxvoraBuilder::new()\n        .configuration(config)?\n        .register_http({service_type}::default())\n        .build()?;\n    host.run().await?;\n    Ok(())\n}}\n"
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

    let created_metadata = create_output_directory(&destination)?;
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
        return match remove_created_directory(&destination, &created_metadata) {
            Ok(()) => Err(format!("extraction failed: {error}")),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("extraction failed: {error}"))
            }
            Err(cleanup_error) => Err(format!(
                "extraction failed: {error}; failed to remove partial output {}: {cleanup_error}",
                destination.display()
            )),
        };
    }
    Ok(format!("extracted `{name}` to {}", destination.display()))
}

mod fs_ops;
mod manifest;
mod render;

use fs_ops::{copy_service_tree, ensure_directory, validate_service_tree};
use manifest::{required_string, toml_string, validate_service_cargo_manifest};
use render::{extraction_readme, placeholder_environment, service_struct_name, standalone_config};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
