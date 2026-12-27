mod profile;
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

/// Best-effort local workspace root for source checkouts. Returns None when the
/// CLI was installed from a registry/tarball and the compile-time path is unavailable.
pub(super) fn local_framework_root_optional() -> Result<Option<PathBuf>, String> {
    let Some(root) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) else {
        return Ok(None);
    };
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("failed to resolve AXVORA workspace: {error}")),
    };
    let facade = root.join("crates/axvora/Cargo.toml");
    if facade.is_file() {
        Ok(Some(root))
    } else {
        Ok(None)
    }
}

pub(super) fn framework_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Dependency line for a CLI running outside a framework checkout.
///
/// A git build knows its revision (`build.rs`) and pins it, so the generated
/// project resolves from the public repository. A registry build can only name
/// its own published version.
pub(super) fn registry_dependency(features: &str) -> String {
    match option_env!("AXVORA_GIT_REVISION") {
        Some(revision) if revision.len() == 40 => format!(
            "axvora = {{ git = \"https://github.com/axvora-rs/axvora\", rev = \"{revision}\"{features} }}"
        ),
        _ => format!(
            "axvora = {{ version = \"{}\"{features} }}",
            framework_version()
        ),
    }
}

pub(super) fn new_project(
    parent: &Path,
    framework_root: Option<&Path>,
    name: &str,
    sqlite: bool,
    runtime: Option<&Path>,
) -> Result<PathBuf, String> {
    validate_project_name(name)?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("{}: {error}", parent.display()))?;
    let (edition, license, rust_version, dependencies, readme_note) = match framework_root {
        Some(framework_root) => {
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
            let workspace_source =
                fs::read_to_string(framework_root.join("Cargo.toml")).map_err(|error| {
                    format!("{}: {error}", framework_root.join("Cargo.toml").display())
                })?;
            let workspace: toml::Value = toml::from_str(&workspace_source)
                .map_err(|error| format!("AXVORA workspace manifest is invalid: {error}"))?;
            let package = workspace
                .get("workspace")
                .and_then(|workspace| workspace.get("package"))
                .ok_or_else(|| "AXVORA workspace has no [workspace.package] settings".to_owned())?;
            let edition = toml_string(required_string(package, "edition")?);
            let license = toml_string(required_string(package, "license")?);
            let rust_version = toml_string(required_string(package, "rust-version")?);
            let axvora_path =
                toml::Value::String(framework_crate.to_string_lossy().into_owned()).to_string();
            let dependencies = profile::dependencies(&axvora_path, runtime, sqlite)?;
            let note = format!(
                "This project uses a Cargo path dependency on the AXVORA checkout at `{}`. Keep that checkout available while building this generated project. `.cargo/config.toml` patches the AXVORA peers to that checkout so they resolve without published revisions; it is local to this machine. To make the project portable, change the dependency to `version = \"{}\"`.",
                framework_root.display(),
                framework_version()
            );
            (edition, license, rust_version, dependencies, note)
        }
        None => {
            if runtime.is_some() {
                return Err(
                    "--runtime-path requires running the CLI from an AXVORA source checkout (local framework root not found)".to_owned(),
                );
            }
            let edition = toml::Value::String("2024".to_owned()).to_string();
            let license = toml::Value::String("Apache-2.0".to_owned()).to_string();
            let rust_version = toml::Value::String("1.94".to_owned()).to_string();
            let features = if sqlite {
                ", features = [\"sqlite-migrations\"]"
            } else {
                ""
            };
            let mut dependencies = registry_dependency(features);
            if sqlite {
                dependencies.push_str("\nsqlx = { version = \"0.9.1\", default-features = false, features = [\"sqlite\", \"runtime-tokio\"] }\ntempfile = \"3\"");
            }
            let note = match option_env!("AXVORA_GIT_REVISION") {
                Some(_) => "This project pins the AXVORA facade to a git revision.".to_owned(),
                None => format!(
                    "This project depends on AXVORA {} from crates.io.",
                    framework_version()
                ),
            };
            (edition, license, rust_version, dependencies, note)
        }
    };
    let patch_config = match framework_root {
        Some(framework_root) => local_patch_config(framework_root)?,
        None => None,
    };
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
    let package_version = toml::Value::String("0.1.0".to_owned()).to_string();
    let manifest = format!(
        "[package]\nname = {name:?}\nversion = {package_version}\nedition = {edition}\nlicense = {license}\nrust-version = {rust_version}\n\n[dependencies]\nasync-trait = \"0.1\"\n{dependencies}\nserde = {{ version = \"1\", features = [\"derive\"] }}\nserde_json = \"1\"\ntokio = {{ version = \"1\", features = [\"macros\", \"rt-multi-thread\"] }}\n\n[dev-dependencies]\ntower = {{ version = \"0.5\", features = [\"util\"] }}\n"
    );
    let mut config = format!(
        "[application]\nname = {name:?}\nenvironment = \"development\"\n\n[services.{name}]\nenabled = true\n"
    );
    let struct_name = service_struct_name(name);
    let mut imports = if runtime.is_some() {
        "use axvora_core::{Service, ServiceDescriptor, ServiceId, RouteContract};\nuse axvora_host::{ApplicationConfig, Axvora, AxvoraBuilder, HttpService};\npub use axum;".to_owned()
    } else {
        "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder, HttpService, Service, ServiceDescriptor, ServiceId, RouteContract};\npub use axvora::axum;".to_owned()
    };
    let provider = if sqlite {
        config.push_str("\n[databases.local]\nurl = \"sqlite://workbench.db?mode=rwc\"\n");
        imports.push_str(if runtime.is_some() {
            "\nuse axvora_db as database;\nuse axvora_host::RunningAxvora;"
        } else {
            "\nuse axvora::{database, RunningAxvora};"
        });
        "let builder = builder.register_database_provider(database::sqlite::SqliteProvider)?;"
    } else {
        ""
    };
    let mut library_source = format!(
        "use async_trait::async_trait;\n{imports}\nuse axum::{{Router, routing::get}};\n\nmod resources;\n\nstruct {struct_name};\n\n#[async_trait]\nimpl Service for {struct_name} {{\n    fn descriptor(&self) -> ServiceDescriptor {{\n        let id = ServiceId::new({name:?})\n            .unwrap_or_else(|error| panic!(\"generated service identifier is valid: {{error}}\"));\n        let mut descriptor = ServiceDescriptor::new(id, env!(\"CARGO_PKG_VERSION\"));\n        descriptor.routes.push(RouteContract::new(\"GET\", \"/\"));\n        descriptor\n    }}\n}}\n\nimpl HttpService for {struct_name} {{\n    fn router(&self) -> Router {{\n        Router::new().route(\"/\", get(|| async {{ \"{name} is running\" }}))\n    }}\n}}\n\nfn build_application() -> Result<Axvora, Box<dyn std::error::Error>> {{\n    let source = std::fs::read_to_string(\"axvora.toml\")?;\n    compose(ApplicationConfig::parse(&source)?)\n}}\n\nfn compose(config: ApplicationConfig) -> Result<Axvora, Box<dyn std::error::Error>> {{\n    let builder = AxvoraBuilder::new().configuration(config)?;\n    {provider}\n    let builder = resources::register(builder);\n    Ok(builder.register_http({struct_name}).build()?)\n}}\n\npub fn build_router() -> Result<Router, Box<dyn std::error::Error>> {{\n    Ok(build_application()?.into_router())\n}}\n\npub async fn run() -> Result<(), Box<dyn std::error::Error>> {{\n    build_application()?.run().await?;\n    Ok(())\n}}\n"
    );
    if sqlite {
        library_source.push_str(profile::TEST_DATABASE);
    }
    let logging = if runtime.is_some() {
        r#"if std::env::var("AXVORA_ENV").as_deref() == Ok("development") && std::env::var("AXVORA_REQUEST_DEBUG").as_deref() == Ok("queries") {
        use axvora_observability::logging::{init_logging, LogConfig, LogLevel};
        init_logging(&LogConfig::new(LogLevel::Info))?;
    }"#
    } else {
        ""
    };
    let crate_name = name.replace('-', "_");
    let binary_source = format!(
        "#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {{\n    {logging}\n    {crate_name}::run().await\n}}\n"
    );
    let readme = format!(
        "# {name}\n\nA minimal AXVORA application. Start it with `cargo run`, then open <http://127.0.0.1:3000/> and check <http://127.0.0.1:3000/health/live>. Override the listener with `AXVORA_LISTEN_ADDR` (for example `127.0.0.1:3001`).\n\n{readme_note}\n"
    );

    let created_metadata = super::file_ops::create_output_directory(&destination)?;
    let result = (|| {
        super::file_ops::write_new_file(&destination.join("Cargo.toml"), &manifest)?;
        super::file_ops::write_new_file(&destination.join("axvora.toml"), &config)?;
        super::file_ops::write_new_file(&destination.join("README.md"), &readme)?;
        super::file_ops::write_new_file(
            &destination.join(".gitignore"),
            "/target/\n/.axvora/\n/workbench.db*\n",
        )?;
        if let Some(patch_config) = &patch_config {
            let cargo_dir = destination.join(".cargo");
            fs::create_dir(&cargo_dir).map_err(|error| error.to_string())?;
            super::file_ops::write_new_file(&cargo_dir.join("config.toml"), patch_config)?;
        }
        if sqlite {
            fs::create_dir(destination.join("migrations")).map_err(|e| e.to_string())?;
        }
        let source_dir = destination.join("src");
        fs::create_dir(&source_dir).map_err(|error| error.to_string())?;
        super::file_ops::write_new_file(&source_dir.join("lib.rs"), &library_source)?;
        super::file_ops::write_new_file(&source_dir.join("main.rs"), &binary_source)?;
        let resources_dir = source_dir.join("resources");
        fs::create_dir(&resources_dir).map_err(|error| error.to_string())?;
        fs::create_dir(destination.join("services")).map_err(|error| error.to_string())?;
        super::file_ops::write_new_file(
            &resources_dir.join("mod.rs"),
            "use crate::AxvoraBuilder;\n\n    // AXVORA_RESOURCE_MODULES\n\npub fn register(builder: AxvoraBuilder) -> AxvoraBuilder {\n    // AXVORA_RESOURCE_SERVICES\n    builder\n}\n",
        )?;
        Ok::<(), String>(())
    })();
    if let Err(error) = result {
        return match super::file_ops::remove_created_directory(&destination, &created_metadata) {
            Ok(()) => Err(format!("failed to generate project files: {error}")),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(format!("failed to generate project files: {error}"))
            }
            Err(cleanup_error) => Err(format!(
                "failed to generate project files: {error}; failed to remove partial output {}: {cleanup_error}",
                destination.display()
            )),
        };
    }
    Ok(destination)
}

/// Local source patches for a project that path-depends on this checkout.
///
/// A path dependency only replaces the facade; its peer crates still declare
/// git sources pinned to public revisions. Those revisions carry older
/// manifests, so resolution fails against the current version requirement.
/// The coordinator checkout already resolves this with a `[patch]` table in
/// `.cargo/config.toml`; copy it into the generated project with absolute
/// paths so the project builds outside the coordinator root. Returns `None`
/// when no coordinator patch table is available (registry-style checkout).
fn local_patch_config(framework_root: &Path) -> Result<Option<String>, String> {
    let Some(coordinator) = framework_root.parent() else {
        return Ok(None);
    };
    let path = coordinator.join(".cargo/config.toml");
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let document: toml::Value = toml::from_str(&source)
        .map_err(|error| format!("{}: invalid Cargo config TOML: {error}", path.display()))?;
    let Some(patch) = document.get("patch") else {
        return Ok(None);
    };
    let patch = patch
        .as_table()
        .ok_or_else(|| format!("{}: Cargo config `patch` must be a table", path.display()))?;
    let mut rendered = String::from(
        "# Local development only: this project path-depends on an AXVORA\n# checkout, so its peer crates are patched to the local sources instead\n# of public git revisions. Regenerate with `axvora new`.\n",
    );
    for (source_url, entries) in patch {
        let entries = entries
            .as_table()
            .ok_or_else(|| format!("{}: patch source entries must be tables", path.display()))?;
        rendered.push_str(&format!("\n[patch.{source_url:?}]\n"));
        for (name, specification) in entries {
            let mut specification = specification.clone();
            let dependency = specification
                .as_table_mut()
                .ok_or_else(|| format!("{}: patch for `{name}` must be a table", path.display()))?;
            let relative = dependency
                .get("path")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| {
                    format!("{}: patch for `{name}` must declare a path", path.display())
                })?;
            let absolute = coordinator.join(relative);
            dependency.insert(
                "path".into(),
                toml::Value::String(absolute.to_string_lossy().into()),
            );
            rendered.push_str(&format!("{name} = {specification}\n"));
        }
    }
    Ok(Some(rendered))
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

    use super::{local_patch_config, new_project, registry_dependency};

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

        let project = new_project(
            parent.path(),
            Some(framework_root()),
            "sales-api",
            false,
            None,
        )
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
            fs::read_to_string(project.join("src/lib.rs"))
                .unwrap_or_default()
                .contains("struct SalesApiService")
        );
        assert!(
            fs::read_to_string(project.join("src/lib.rs"))
                .unwrap_or_default()
                .contains("resources::register(builder)")
        );
        assert!(
            fs::read_to_string(project.join("src/lib.rs"))
                .unwrap_or_default()
                .contains("pub fn build_router()")
        );
        assert_eq!(
            fs::read(framework_root().join("Cargo.toml")).unwrap_or_default(),
            workspace_before
        );
    }

    #[cfg(unix)]
    #[cfg(unix)]
    #[test]
    fn path_project_patches_peers_to_the_local_checkout() {
        // Build a synthetic coordinator so this assertion holds in isolated CI
        // checkouts (no sibling `.cargo/config.toml`) as well as the full
        // coordinator tree used for local development.
        let coordinator = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        fs::create_dir_all(coordinator.path().join(".cargo"))
            .unwrap_or_else(|error| panic!("{error}"));
        fs::write(
            coordinator.path().join(".cargo/config.toml"),
            "[patch.\"https://github.com/axvora-rs/foundation\"]\naxvora-core = { path = \"foundation/crates/axvora-core\" }\n",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let framework = coordinator.path().join("axvora");
        std::os::unix::fs::symlink(framework_root(), &framework)
            .unwrap_or_else(|error| panic!("link framework into coordinator: {error}"));

        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let project = new_project(parent.path(), Some(&framework), "patched-api", false, None)
            .unwrap_or_else(|error| panic!("project generation should succeed: {error}"));

        let config = fs::read_to_string(project.join(".cargo/config.toml"))
            .unwrap_or_else(|error| panic!("generated patch config: {error}"));
        assert!(config.contains("[patch."));
        assert!(
            config.contains("foundation/crates/axvora-core"),
            "patch embeds the coordinator crate path: {config}"
        );
        assert!(
            config.contains("path = \"/"),
            "patch paths are absolute: {config}"
        );
        assert!(
            !config.contains("path = \"axvora/") && !config.contains("path = \"foundation/"),
            "patch paths must not stay relative: {config}"
        );
    }

    #[test]
    fn local_patch_config_distinguishes_absence_from_invalid_content() {
        let coordinator = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let framework = coordinator.path().join("axvora");
        fs::create_dir(&framework).unwrap_or_else(|error| panic!("{error}"));
        assert!(local_patch_config(&framework).is_ok_and(|config| config.is_none()));

        fs::create_dir_all(coordinator.path().join(".cargo"))
            .unwrap_or_else(|error| panic!("{error}"));
        fs::write(coordinator.path().join(".cargo/config.toml"), "[patch\n")
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(local_patch_config(&framework).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn local_patch_config_reports_unexpected_filesystem_errors() {
        let coordinator = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let framework = coordinator.path().join("axvora");
        fs::create_dir(&framework).unwrap_or_else(|error| panic!("{error}"));
        fs::create_dir_all(coordinator.path().join(".cargo/config.toml"))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(local_patch_config(&framework).is_err());
    }

    #[test]
    fn creates_registry_application_without_a_framework_checkout() {
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let project = new_project(parent.path(), None, "registry-api", false, None)
            .unwrap_or_else(|error| panic!("registry project generation should succeed: {error}"));

        let manifest = fs::read_to_string(project.join("Cargo.toml"))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(!manifest.contains("path ="), "no workspace path dependency");
        assert!(manifest.contains("axvora = {"));
        assert!(project.join("axvora.toml").is_file());
        assert!(project.join("src/main.rs").is_file());
        assert!(project.join("services").is_dir());
        let readme = fs::read_to_string(project.join("README.md")).unwrap_or_default();
        assert!(!readme.contains("crates/axvora"));
    }

    #[test]
    fn sqlite_registry_scaffold_matches_published_host_config_api() {
        // Regression: published axvora-cli 0.2.1 emitted `reseal_integrity()` after
        // host integrity digests were removed in runtime tip 31da0f73. Generated
        // `--sqlite` apps must compile against crates.io ApplicationConfig.
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let project = new_project(parent.path(), None, "sqlite-api", true, None)
            .unwrap_or_else(|error| panic!("sqlite registry project should succeed: {error}"));
        let library = fs::read_to_string(project.join("src/lib.rs"))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(
            library.contains("pub async fn start_test()"),
            "sqlite scaffold must emit start_test"
        );
        assert!(
            !library.contains("reseal_integrity"),
            "generated start_test must not call removed ApplicationConfig::reseal_integrity"
        );
        assert!(
            library.contains("config.environment = \"test\""),
            "isolated tests still set environment=test"
        );
        let manifest = fs::read_to_string(project.join("Cargo.toml"))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(manifest.contains("sqlite-migrations") || manifest.contains("sqlite"));
    }

    #[test]
    fn registry_scaffold_rejects_a_runtime_path() {
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        assert!(
            new_project(
                parent.path(),
                None,
                "demo",
                false,
                Some(Path::new("runtime"))
            )
            .is_err()
        );
    }

    #[test]
    fn registry_dependency_never_uses_a_workspace_path() {
        let dependency = registry_dependency("");
        assert!(!dependency.contains("path ="));
        if option_env!("AXVORA_GIT_REVISION").is_some() {
            assert!(dependency.contains("git = \"https://github.com/axvora-rs/axvora\""));
            assert!(dependency.contains("rev ="));
        } else {
            assert!(dependency.contains(&format!("version = \"{}\"", env!("CARGO_PKG_VERSION"))));
        }
    }

    #[test]
    fn refuses_invalid_or_existing_project_targets_without_overwriting() {
        let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        assert!(
            new_project(
                parent.path(),
                Some(framework_root()),
                "../escape",
                false,
                None
            )
            .is_err()
        );
        assert!(!parent.path().join("escape").exists());

        let existing = parent.path().join("existing");
        fs::create_dir(&existing).unwrap_or_else(|error| panic!("{error}"));
        fs::write(existing.join("owned.txt"), "keep me").unwrap_or_else(|error| panic!("{error}"));
        assert!(
            new_project(
                parent.path(),
                Some(framework_root()),
                "existing",
                false,
                None
            )
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(existing.join("owned.txt")).unwrap_or_default(),
            "keep me"
        );
    }
}
