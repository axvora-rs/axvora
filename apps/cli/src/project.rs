use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn local_framework_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or_else(|| "CLI manifest is not nested in an AXVORA workspace".to_owned())?
        .canonicalize()
        .map_err(|error| format!("failed to resolve AXVORA workspace: {error}"))
}

pub(super) fn new_project(
    parent: &Path,
    framework_root: &Path,
    name: &str,
) -> Result<PathBuf, String> {
    validate_project_name(name)?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("{}: {error}", parent.display()))?;
    let framework_root = framework_root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", framework_root.display()))?;
    let framework_crate = framework_root.join("crates/axvora");
    if !framework_crate.join("Cargo.toml").is_file() {
        return Err(format!(
            "AXVORA facade manifest was not found at {}",
            framework_crate.display()
        ));
    }
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Ok(_) => {
            return Err(format!(
                "project path already exists: {}",
                destination.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", destination.display())),
    }

    let workspace_source = fs::read_to_string(framework_root.join("Cargo.toml"))
        .map_err(|error| format!("{}: {error}", framework_root.join("Cargo.toml").display()))?;
    let workspace: toml::Value = toml::from_str(&workspace_source)
        .map_err(|error| format!("AXVORA workspace manifest is invalid: {error}"))?;
    let package = workspace
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .ok_or_else(|| "AXVORA workspace has no [workspace.package] settings".to_owned())?;
    let edition = toml_string(required_string(package, "edition")?);
    let license = toml_string(required_string(package, "license")?);
    let rust_version = toml_string(required_string(package, "rust-version")?);
    let package_version = toml::Value::String("0.1.0".to_owned()).to_string();
    let axvora_path =
        toml::Value::String(framework_crate.to_string_lossy().into_owned()).to_string();
    let manifest = format!(
        "[package]\nname = {name:?}\nversion = {package_version}\nedition = {edition}\nlicense = {license}\nrust-version = {rust_version}\n\n[dependencies]\nasync-trait = \"0.1\"\naxvora = {{ path = {axvora_path} }}\ntokio = {{ version = \"1\", features = [\"macros\", \"rt-multi-thread\"] }}\n"
    );
    let config = format!(
        "[application]\nname = {name:?}\nenvironment = \"development\"\n\n[services.{name}]\nenabled = true\n"
    );
    let struct_name = service_struct_name(name);
    let source = format!(
        "use async_trait::async_trait;\nuse axvora::{{\n    AxvoraBuilder, HttpService, Service, ServiceDescriptor, ServiceId,\n    axum::{{Router, routing::get}},\n}};\n\nstruct {struct_name};\n\n#[async_trait]\nimpl Service for {struct_name} {{\n    fn descriptor(&self) -> ServiceDescriptor {{\n        let id = ServiceId::new({name:?})\n            .unwrap_or_else(|error| panic!(\"generated service identifier is valid: {{error}}\"));\n        let mut descriptor = ServiceDescriptor::new(id, env!(\"CARGO_PKG_VERSION\"));\n        descriptor.routes.push(axvora::RouteContract {{\n            method: \"GET\".to_owned(),\n            path: \"/\".to_owned(),\n        }});\n        descriptor\n    }}\n}}\n\nimpl HttpService for {struct_name} {{\n    fn router(&self) -> Router {{\n        Router::new().route(\"/\", get(|| async {{ \"{name} is running\" }}))\n    }}\n}}\n\n#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {{\n    let source = std::fs::read_to_string(\"axvora.toml\")?;\n    let config = axvora::ApplicationConfig::parse(&source)?;\n    AxvoraBuilder::new()\n        .configuration(config)?\n        .register_http({struct_name})\n        .build()?\n        .run()\n        .await?;\n    Ok(())\n}}\n"
    );
    let readme = format!(
        "# {name}\n\nA minimal AXVORA application. Start it with `cargo run` and open <http://127.0.0.1:3000/>.\n\nThis project uses a Cargo path dependency on the AXVORA checkout at `{}`. Keep that checkout available while building this generated project. After AXVORA is published, change the dependency to its registry version if you want to move this project independently.\n",
        framework_root.display()
    );

    fs::create_dir(&destination).map_err(|error| format!("{}: {error}", destination.display()))?;
    let result = (|| {
        super::write_new_file(&destination.join("Cargo.toml"), &manifest)?;
        super::write_new_file(&destination.join("axvora.toml"), &config)?;
        super::write_new_file(&destination.join("README.md"), &readme)?;
        let source_dir = destination.join("src");
        fs::create_dir(&source_dir).map_err(|error| error.to_string())?;
        super::write_new_file(&source_dir.join("main.rs"), &source)?;
        Ok::<(), String>(())
    })();
    if let Err(error) = result {
        fs::remove_dir_all(&destination).map_err(|cleanup| {
            format!("failed to generate project files: {error}; cleanup failed: {cleanup}")
        })?;
        return Err(format!("failed to generate project files: {error}"));
    }
    Ok(destination)
}

fn validate_project_name(name: &str) -> Result<(), String> {
    let mut parts = name.split('-');
    let Some(first) = parts.next() else {
        return Err(project_name_error());
    };
    if first.is_empty()
        || !first
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        || !matches!(first.as_bytes().first(), Some(b'a'..=b'z'))
        || parts.any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
    {
        return Err(project_name_error());
    }
    Ok(())
}

fn project_name_error() -> String {
    "project names must start with a lowercase ASCII letter and contain lowercase letters, digits, or single hyphens between non-empty segments".to_owned()
}

fn required_string(table: &toml::Value, key: &str) -> Result<String, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("AXVORA workspace setting `{key}` must be a string"))
}

fn toml_string(value: String) -> String {
    toml::Value::String(value).to_string()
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

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::new_project;

    fn framework_root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap_or_else(|| panic!("CLI manifest must be in the AXVORA workspace"))
    }

    #[test]
    fn creates_standalone_application_files_without_mutating_the_framework_workspace() {
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let workspace_before =
            fs::read(framework_root().join("Cargo.toml")).unwrap_or_else(|error| panic!("{error}"));

        let project = new_project(parent.path(), framework_root(), "sales-api")
            .unwrap_or_else(|error| panic!("project generation should succeed: {error}"));

        assert!(project.join("Cargo.toml").is_file());
        assert!(project.join("axvora.toml").is_file());
        assert!(project.join("README.md").is_file());
        assert!(project.join("src/main.rs").is_file());
        let manifest = fs::read_to_string(project.join("Cargo.toml")).unwrap_or_default();
        assert!(manifest.contains("name = \"sales-api\""));
        assert!(manifest.contains("crates/axvora"));
        let manifest: toml::Value = toml::from_str(&manifest)
            .unwrap_or_else(|error| panic!("valid Cargo manifest: {error}"));
        assert_eq!(manifest["package"]["edition"].as_str(), Some("2024"));
        assert_eq!(manifest["package"]["license"].as_str(), Some("Apache-2.0"));
        assert_eq!(manifest["package"]["rust-version"].as_str(), Some("1.94"));
        assert!(
            fs::read_to_string(project.join("src/main.rs"))
                .unwrap_or_default()
                .contains("struct SalesApiService")
        );
        assert_eq!(
            fs::read(framework_root().join("Cargo.toml")).unwrap_or_default(),
            workspace_before
        );
    }

    #[test]
    fn refuses_invalid_or_existing_project_targets_without_overwriting() {
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        assert!(new_project(parent.path(), framework_root(), "../escape").is_err());
        assert!(!parent.path().join("escape").exists());

        let existing = parent.path().join("existing");
        fs::create_dir(&existing).unwrap_or_else(|error| panic!("{error}"));
        fs::write(existing.join("owned.txt"), "keep me").unwrap_or_else(|error| panic!("{error}"));
        assert!(new_project(parent.path(), framework_root(), "existing").is_err());
        assert_eq!(
            fs::read_to_string(existing.join("owned.txt")).unwrap_or_default(),
            "keep me"
        );
    }
}
