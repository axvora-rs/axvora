use std::{
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use toml_edit::{DocumentMut, Item};

use super::git_snapshot::GitSnapshot;
use super::scope::{ApplicationScope, CargoPackageScope, CargoWorkspaceScope};
use crate::file_ops::ensure_regular_file;

const BUILDER_LINE: &str = "let builder = AxvoraBuilder::new().configuration(config)?;";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CompositionContract {
    Managed {
        library: PathBuf,
        facade_dependency: String,
    },
    Manual {
        instruction: String,
    },
}

/// Read-only inspection of Cargo and the supported application composition seam.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProjectInspection {
    pub(crate) workspace: Option<CargoWorkspaceScope>,
    pub(crate) package: CargoPackageScope,
    pub(crate) application: ApplicationScope,
    pub(crate) contract: CompositionContract,
    pub(crate) git_snapshot: Option<GitSnapshot>,
}

impl ProjectInspection {
    pub(crate) fn inspect(manifest: &Path) -> Result<Self, String> {
        ensure_regular_file(manifest)?;
        let manifest_source = fs::read_to_string(manifest)
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let document = DocumentMut::from_str(&manifest_source)
            .map_err(|error| format!("{}: invalid Cargo.toml: {error}", manifest.display()))?;
        let Some(package) = document.get("package").and_then(Item::as_table) else {
            return Err(format!(
                "{} is a Cargo workspace manifest, not an application package; pass --manifest for the application package Cargo.toml",
                manifest.display()
            ));
        };
        let name = package
            .get("name")
            .and_then(Item::as_str)
            .ok_or_else(|| format!("{} has no Cargo package name", manifest.display()))?
            .to_owned();
        let manifest = manifest
            .canonicalize()
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let package_scope = CargoPackageScope {
            manifest: manifest.clone(),
            name,
        };
        let package_root = manifest
            .parent()
            .ok_or_else(|| format!("{} has no parent directory", manifest.display()))?
            .to_path_buf();
        let workspace = if document.get("workspace").and_then(Item::as_table).is_some() {
            Some(CargoWorkspaceScope {
                manifest: manifest.clone(),
            })
        } else {
            find_workspace(&manifest)?
        };
        let application = ApplicationScope {
            root: package_root.clone(),
            package: package_scope.clone(),
        };
        let git_snapshot = GitSnapshot::capture(&package_root)?;
        let contract = inspect_composition_contract(&document, &package_root, workspace.as_ref())?;
        Ok(Self {
            workspace,
            package: package_scope,
            application,
            contract,
            git_snapshot,
        })
    }

    pub(crate) fn scope_description(&self) -> String {
        match &self.workspace {
            Some(workspace) => format!(
                "package `{}` in Cargo workspace `{}` (application `{}`)",
                self.package.name,
                workspace.manifest.display(),
                self.application.root.display()
            ),
            None => format!(
                "package `{}` (application `{}`)",
                self.package.name,
                self.application.root.display()
            ),
        }
    }
}

fn find_workspace(package_manifest: &Path) -> Result<Option<CargoWorkspaceScope>, String> {
    let Some(package_root) = package_manifest.parent() else {
        return Ok(None);
    };
    for ancestor in package_root.ancestors() {
        let candidate = ancestor.join("Cargo.toml");
        if candidate == package_manifest {
            continue;
        }
        let source = match fs::read_to_string(&candidate) {
            Ok(source) => source,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", candidate.display())),
        };
        let document = DocumentMut::from_str(&source)
            .map_err(|error| format!("{}: invalid Cargo.toml: {error}", candidate.display()))?;
        if document.get("workspace").and_then(Item::as_table).is_some() {
            let manifest = candidate
                .canonicalize()
                .map_err(|error| format!("{}: {error}", candidate.display()))?;
            return Ok(Some(CargoWorkspaceScope { manifest }));
        }
    }
    Ok(None)
}

fn inspect_composition_contract(
    manifest: &DocumentMut,
    package_root: &Path,
    workspace: Option<&CargoWorkspaceScope>,
) -> Result<CompositionContract, String> {
    let Some(dependencies) = manifest.get("dependencies").and_then(Item::as_table) else {
        return Ok(manual(
            "add a direct `axvora` dependency to the application package",
        ));
    };
    let mut facade_dependency = None;
    for (name, dependency) in dependencies.iter() {
        let package = match dependency {
            Item::Table(table) => table.get("package").and_then(Item::as_str),
            Item::Value(toml_edit::Value::InlineTable(table)) => {
                table.get("package").and_then(toml_edit::Value::as_str)
            }
            _ => None,
        };
        if name == "axvora" || package == Some("axvora") {
            facade_dependency = Some(name.to_owned());
            break;
        }
        let inherited = match dependency {
            Item::Table(table) => table.get("workspace").and_then(Item::as_bool) == Some(true),
            Item::Value(toml_edit::Value::InlineTable(table)) => {
                table.get("workspace").and_then(toml_edit::Value::as_bool) == Some(true)
            }
            _ => false,
        };
        if inherited && workspace_dependency_is_axvora(workspace, name)? {
            facade_dependency = Some(name.to_owned());
            break;
        }
    }
    let Some(facade_dependency) = facade_dependency else {
        return Ok(manual(
            "add a direct dependency on the `axvora` package; workspace aliases need a matching workspace dependency declaration",
        ));
    };
    let library = package_root.join("src/lib.rs");
    match fs::symlink_metadata(&library) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Ok(manual("provide a regular `src/lib.rs` composition root"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(manual(
                "add a supported `src/lib.rs` composition root or integrate the provider manually",
            ));
        }
        Err(error) => return Err(format!("{}: {error}", library.display())),
    }
    let source =
        fs::read_to_string(&library).map_err(|error| format!("{}: {error}", library.display()))?;
    if source.matches(BUILDER_LINE).count() != 1 {
        return Ok(manual(
            "ensure `src/lib.rs` has exactly one supported AXVORA builder line or integrate the provider manually",
        ));
    }
    let crate_name = facade_dependency.replace('-', "_");
    if !source.contains(&format!("use {crate_name}::{{"))
        && !source.contains("use axvora_db as database;")
    {
        return Ok(manual(
            "add the facade import matching the Cargo dependency name or integrate the provider manually",
        ));
    }
    Ok(CompositionContract::Managed {
        library,
        facade_dependency,
    })
}

fn workspace_dependency_is_axvora(
    workspace: Option<&CargoWorkspaceScope>,
    name: &str,
) -> Result<bool, String> {
    let Some(workspace) = workspace else {
        return Ok(false);
    };
    let source = fs::read_to_string(&workspace.manifest)
        .map_err(|error| format!("{}: {error}", workspace.manifest.display()))?;
    let document = DocumentMut::from_str(&source).map_err(|error| {
        format!(
            "{}: invalid Cargo.toml: {error}",
            workspace.manifest.display()
        )
    })?;
    Ok(document
        .get("workspace")
        .and_then(Item::as_table)
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(Item::as_table)
        .and_then(|dependencies| dependencies.get(name))
        .and_then(|dependency| match dependency {
            Item::Table(table) => table.get("package").and_then(Item::as_str),
            Item::Value(toml_edit::Value::InlineTable(table)) => {
                table.get("package").and_then(toml_edit::Value::as_str)
            }
            _ => None,
        })
        == Some("axvora"))
}

fn manual(instruction: &str) -> CompositionContract {
    CompositionContract::Manual {
        instruction: instruction.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "[package]\nname = \"application\"\nversion = \"0.1.0\"\n\n[dependencies]\naxvora = \"0.2.2\"\n";
    const LIB: &str = "use axvora::{ApplicationConfig, Axvora, AxvoraBuilder};\nfn compose(config: ApplicationConfig) {\n    let builder = AxvoraBuilder::new().configuration(config)?;\n}\n";

    #[test]
    fn identifies_package_workspace_and_supported_application_scope()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"application\"]\nresolver = \"3\"\n",
        )?;
        let app = directory.path().join("application");
        fs::create_dir_all(app.join("src"))?;
        fs::write(app.join("Cargo.toml"), MANIFEST)?;
        fs::write(app.join("src/lib.rs"), LIB)?;

        let inspection = ProjectInspection::inspect(&app.join("Cargo.toml"))?;
        assert_eq!(inspection.package.name, "application");
        let workspace_manifest = directory.path().join("Cargo.toml").canonicalize()?;
        assert_eq!(
            inspection.workspace.as_ref().map(|scope| &scope.manifest),
            Some(&workspace_manifest)
        );
        assert_eq!(
            inspection.contract,
            CompositionContract::Managed {
                library: app.join("src/lib.rs").canonicalize()?,
                facade_dependency: "axvora".to_owned(),
            }
        );
        Ok(())
    }

    #[test]
    fn unsupported_structure_is_manual_and_inspection_is_read_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let manifest = directory.path().join("Cargo.toml");
        let original_manifest = MANIFEST.replace("axvora =", "framework =");
        fs::write(&manifest, &original_manifest)?;
        fs::create_dir_all(directory.path().join("src"))?;
        let library = directory.path().join("src/lib.rs");
        fs::write(&library, LIB)?;

        let inspection = ProjectInspection::inspect(&manifest)?;
        assert!(matches!(
            inspection.contract,
            CompositionContract::Manual { ref instruction }
                if instruction.contains("direct dependency on the `axvora` package")
        ));
        assert!(
            inspection
                .scope_description()
                .contains("package `application`")
        );
        assert_eq!(fs::read_to_string(&manifest)?, original_manifest);
        assert_eq!(fs::read_to_string(&library)?, LIB);
        Ok(())
    }

    #[test]
    fn recognizes_a_direct_facade_dependency_alias() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let manifest = directory.path().join("Cargo.toml");
        let aliased_manifest = MANIFEST.replace(
            "axvora = \"0.2.2\"",
            "framework = { package = \"axvora\", version = \"0.2.2\" }",
        );
        fs::write(&manifest, aliased_manifest)?;
        fs::create_dir_all(directory.path().join("src"))?;
        fs::write(
            directory.path().join("src/lib.rs"),
            LIB.replace("use axvora::{", "use framework::{"),
        )?;

        let inspection = ProjectInspection::inspect(&manifest)?;

        assert_eq!(
            inspection.contract,
            CompositionContract::Managed {
                library: directory.path().join("src/lib.rs").canonicalize()?,
                facade_dependency: "framework".to_owned(),
            }
        );
        Ok(())
    }

    #[test]
    fn recognizes_a_workspace_inherited_facade_alias() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let workspace_manifest = directory.path().join("Cargo.toml");
        fs::write(
            &workspace_manifest,
            "[workspace]\nmembers = [\"application\"]\nresolver = \"3\"\n\n[workspace.dependencies]\nframework = { package = \"axvora\", version = \"0.2.2\" }\n",
        )?;
        let app = directory.path().join("application");
        fs::create_dir_all(app.join("src"))?;
        fs::write(
            app.join("Cargo.toml"),
            "[package]\nname = \"application\"\nversion = \"0.1.0\"\n\n[dependencies]\nframework = { workspace = true }\n",
        )?;
        fs::write(
            app.join("src/lib.rs"),
            LIB.replace("use axvora::{", "use framework::{"),
        )?;

        let inspection = ProjectInspection::inspect(&app.join("Cargo.toml"))?;

        assert!(matches!(
            inspection.contract,
            CompositionContract::Managed { ref facade_dependency, .. }
                if facade_dependency == "framework"
        ));
        Ok(())
    }

    #[test]
    fn recognizes_a_package_that_is_also_the_workspace_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let manifest = directory.path().join("Cargo.toml");
        fs::write(
            &manifest,
            format!("[workspace]\nresolver = \"3\"\n\n{MANIFEST}"),
        )?;
        fs::create_dir_all(directory.path().join("src"))?;
        fs::write(directory.path().join("src/lib.rs"), LIB)?;

        let inspection = ProjectInspection::inspect(&manifest)?;
        assert_eq!(inspection.package.name, "application");
        assert_eq!(
            inspection.workspace.as_ref().map(|scope| &scope.manifest),
            Some(&manifest.canonicalize()?)
        );
        Ok(())
    }
}
