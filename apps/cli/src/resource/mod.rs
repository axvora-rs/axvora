use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

use tokio::process::Command;

use super::{
    file_ops::{atomic_write, write_new_file},
    output::{Signal, human_line, human_status},
};

const MODULES_MARKER: &str = "    // AXVORA_RESOURCE_MODULES";
const SERVICES_MARKER: &str = "    // AXVORA_RESOURCE_SERVICES";

pub(super) async fn scaffold(
    root: &Path,
    name: &str,
    dry_run: bool,
    database: Option<&str>,
) -> Result<(), String> {
    validate_name(name)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let source_dir = root.join("src");
    let resources_dir = source_dir.join("resources");
    let services_dir = root.join("services");
    let service_dir = services_dir.join(name);
    let route_manifest_path = service_dir.join("service.toml");
    resource_registration_source(&source_dir)?;
    let modules_path = resources_dir.join("mod.rs");
    let config_path = root.join("axvora.toml");
    let manifest_path = root.join("Cargo.toml");
    for path in [&source_dir, &resources_dir, &services_dir] {
        let metadata =
            fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "refusing unsafe resource directory: {}",
                path.display()
            ));
        }
    }
    let manifest = read_file(&manifest_path)?;
    validate_project_manifest(&manifest)?;
    let config = read_file(&config_path)?;
    if let Some(db) = database {
        sqlite::validate(&root, db, name)?;
    }
    let local = manifest
        .parse::<toml::Value>()
        .map_err(|e| e.to_string())?
        .get("dependencies")
        .and_then(|deps| deps.get("axvora-host"))
        .is_some();
    let updated_config = register_service(&config, name, database)?;
    let (module_source, old_modules) = match fs::symlink_metadata(&modules_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!(
                "refusing unsafe resource module file: {}",
                modules_path.display()
            ));
        }
        Ok(_) => {
            let source = read_file(&modules_path)?;
            (source.clone(), Some(source))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
            format!(
                "use axvora::AxvoraBuilder;\n\n{MODULES_MARKER}\n\npub fn register(builder: AxvoraBuilder) -> AxvoraBuilder {{\n{SERVICES_MARKER}\n    builder\n}}\n"
            ),
            None,
        ),
        Err(error) => return Err(format!("{}: {error}", modules_path.display())),
    };
    if !module_source.contains(MODULES_MARKER) || !module_source.contains(SERVICES_MARKER) {
        return Err(format!(
            "{} is missing generated resource markers; leaving existing source untouched",
            modules_path.display()
        ));
    }
    let module_path = resources_dir.join(format!("{name}.rs"));
    match fs::symlink_metadata(&module_path) {
        Ok(_) => {
            return Err(format!(
                "resource already exists: {}",
                module_path.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", module_path.display())),
    }
    match fs::symlink_metadata(&service_dir) {
        Ok(_) => {
            return Err(format!(
                "service route manifest already exists: {}",
                route_manifest_path.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", service_dir.display())),
    }
    let updated_modules =
        insert_after_marker(&module_source, MODULES_MARKER, &format!("pub mod {name};"));
    let type_name = type_name(name);
    let updated_services = insert_after_marker(
        &updated_modules,
        SERVICES_MARKER,
        &format!("let builder = builder.register_http({name}::{type_name}Resource::default());"),
    );
    let files = [
        Path::new("axvora.toml").to_path_buf(),
        Path::new("src/resources/mod.rs").to_path_buf(),
        PathBuf::from(format!("src/resources/{name}.rs")),
        PathBuf::from(format!("services/{name}/service.toml")),
    ];
    if dry_run {
        human_status(
            Signal::Info,
            &format!("Resource `{name}` preview; no files changed"),
        );
        if database.is_some() {
            human_line(&format!(
                "  migrations/<version>_{name}.up.sql and .down.sql"
            ));
            human_line(&sqlite::migration(name));
            human_line(&format!("DROP TABLE \"{name}\";"));
        }
        for path in files {
            human_line(&format!("  {}", path.display()));
        }
        human_line(&format!(
            "  REST routes: GET, POST /{name}; GET, PUT, DELETE /{name}/{{id}}"
        ));
        return Ok(());
    }

    let old_config = config;
    let lock_path = root.join("Cargo.lock");
    let old_lock = match fs::read_to_string(&lock_path) {
        Ok(contents) => Some(contents),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", lock_path.display())),
    };
    write_new_file(
        &module_path,
        &resource_source(name, &type_name, database, local),
    )
    .map_err(|error| format!("{}: {error}", module_path.display()))?;
    if let Err(error) = fs::create_dir(&service_dir) {
        let primary = format!("{}: {error}", service_dir.display());
        return Err(cleanup_partial_resource(
            &module_path,
            &service_dir,
            false,
            primary,
        ));
    }
    if let Err(error) = write_new_file(&route_manifest_path, &resource_routes(name)) {
        let primary = format!("{}: {error}", route_manifest_path.display());
        return Err(cleanup_partial_resource(
            &module_path,
            &service_dir,
            true,
            primary,
        ));
    }
    let write_result = atomic_write(&modules_path, &updated_services)
        .and_then(|_| atomic_write(&config_path, &updated_config));
    if let Err(error) = write_result {
        rollback(
            &root,
            name,
            old_modules.as_deref(),
            &old_config,
            old_lock.as_deref(),
        )?;
        return Err(format!("failed to register resource `{name}`: {error}"));
    }

    let migrations = if database.is_some() {
        match sqlite::write_pair(&root, name) {
            Ok(paths) => paths,
            Err(error) => {
                rollback(
                    &root,
                    name,
                    old_modules.as_deref(),
                    &old_config,
                    old_lock.as_deref(),
                )?;
                return Err(error);
            }
        }
    } else {
        Vec::new()
    };
    human_status(
        Signal::Info,
        "Compiling generated resource and running project tests",
    );
    let output = match Command::new("cargo")
        .args(["test", "--manifest-path"])
        .arg(&manifest_path)
        .current_dir(&root)
        .env("CARGO_TERM_COLOR", "never")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
    {
        Ok(output) => output,
        Err(error) => {
            sqlite::remove_pair(&migrations)?;
            rollback(
                &root,
                name,
                old_modules.as_deref(),
                &old_config,
                old_lock.as_deref(),
            )?;
            return Err(format!("failed to verify generated resource: {error}"));
        }
    };
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stdout.is_empty() {
            human_line(stdout.trim_end());
        }
        if !stderr.is_empty() {
            human_line(stderr.trim_end());
        }
        sqlite::remove_pair(&migrations)?;
        rollback(
            &root,
            name,
            old_modules.as_deref(),
            &old_config,
            old_lock.as_deref(),
        )?;
        return Err("generated resource did not compile or its CRUD integration tests failed; generated source changes were rolled back".to_owned());
    }
    if let Some(stdout) = String::from_utf8_lossy(&output.stdout).lines().last() {
        human_line(stdout);
    }
    human_status(
        Signal::Success,
        &format!("Generated and verified CRUD resource `{name}`"),
    );
    Ok(())
}

fn resource_registration_source(source_dir: &Path) -> Result<PathBuf, String> {
    for path in [source_dir.join("lib.rs"), source_dir.join("main.rs")] {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(format!(
                    "refusing unsafe resource source file: {}",
                    path.display()
                ));
            }
            Ok(_) => {
                let source = read_file(&path)?;
                if source.contains("mod resources;")
                    && source.contains("resources::register(builder)")
                {
                    return Ok(path);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Err("this project does not have AXVORA resource registration points; create it with `axvora new` or add `mod resources;` and `resources::register(builder)` to src/lib.rs or src/main.rs".to_owned())
}

fn cleanup_partial_resource(
    module_path: &Path,
    service_dir: &Path,
    remove_service_dir: bool,
    cause: String,
) -> String {
    let mut failures = Vec::new();
    if let Err(error) = fs::remove_file(module_path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        failures.push(format!("{}: {error}", module_path.display()));
    }
    if remove_service_dir
        && let Err(error) = fs::remove_dir(service_dir)
        && error.kind() != std::io::ErrorKind::NotFound
        && error.kind() != std::io::ErrorKind::DirectoryNotEmpty
    {
        failures.push(format!("{}: {error}", service_dir.display()));
    }
    if failures.is_empty() {
        cause
    } else {
        format!("{cause}; cleanup failed: {}", failures.join("; "))
    }
}

fn type_name(name: &str) -> String {
    let mut result = String::new();
    for segment in name.split('_') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            result.push(first.to_ascii_uppercase());
            result.extend(chars);
        }
    }
    result
}

fn rollback(
    root: &Path,
    name: &str,
    old_modules: Option<&str>,
    old_config: &str,
    old_lock: Option<&str>,
) -> Result<(), String> {
    let module_path = root.join("src/resources").join(format!("{name}.rs"));
    let route_manifest_path = root.join("services").join(name).join("service.toml");
    let modules_path = root.join("src/resources/mod.rs");
    let config_path = root.join("axvora.toml");
    let lock_path = root.join("Cargo.lock");
    let mut failures = Vec::new();
    if let Err(error) = fs::remove_file(&module_path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        failures.push(error.to_string());
    }
    if let Err(error) = fs::remove_file(&route_manifest_path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        failures.push(error.to_string());
    }
    if let Some(service_dir) = route_manifest_path.parent()
        && let Err(error) = fs::remove_dir(service_dir)
        && error.kind() != std::io::ErrorKind::NotFound
        && error.kind() != std::io::ErrorKind::DirectoryNotEmpty
    {
        failures.push(error.to_string());
    }
    if let Some(contents) = old_modules {
        if let Err(error) = atomic_write(&modules_path, contents) {
            failures.push(error.to_string());
        }
    } else if let Err(error) = fs::remove_file(&modules_path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        failures.push(error.to_string());
    }
    if let Err(error) = atomic_write(&config_path, old_config) {
        failures.push(error.to_string());
    }
    match old_lock {
        Some(contents) => {
            if let Err(error) = atomic_write(&lock_path, contents) {
                failures.push(error.to_string());
            }
        }
        None => {
            if let Err(error) = fs::remove_file(&lock_path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                failures.push(error.to_string());
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "resource rollback incomplete: {}",
            failures.join("; ")
        ))
    }
}

mod sqlite;
mod templates;
mod validation;

use templates::{resource_routes, resource_source};
use validation::{
    insert_after_marker, read_file, register_service, validate_name, validate_project_manifest,
};
