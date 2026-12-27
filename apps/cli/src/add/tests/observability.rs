use super::*;

const MAIN: &str = "#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n    app::run().await\n}\n";

fn observability_project() -> Result<(tempfile::TempDir, PathBuf), Box<dyn std::error::Error>> {
    let (directory, manifest, _) = project(MANIFEST, CONFIG)?;
    fs::write(directory.path().join("src/main.rs"), MAIN)?;
    Ok((directory, manifest))
}

#[test]
fn adds_and_removes_logging_with_feature_ownership() -> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest) = observability_project()?;
    add_observability(&manifest, false)?;
    let main = fs::read_to_string(directory.path().join("src/main.rs"))?;
    assert!(main.contains("axvora::observability::logging::init_logging"));
    assert!(main.contains("axvora:observability-logging"));
    assert_eq!(features(&manifest)?, vec!["api", "observability-logging"]);

    add_observability(&manifest, true)?;
    assert_eq!(
        fs::read_to_string(directory.path().join("src/main.rs"))?,
        MAIN
    );
    assert_eq!(features(&manifest)?, vec!["api"]);
    Ok(())
}

#[test]
fn repeated_installation_is_a_verified_no_op_and_preserves_user_edits()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest) = observability_project()?;
    add_observability(&manifest, false)?;
    let main_path = directory.path().join("src/main.rs");
    let installed = fs::read_to_string(&main_path)?;
    let manifest_before = fs::read_to_string(&manifest)?;
    let message = add_observability(&manifest, false)?;
    assert!(message.contains("already configured and verified"));
    assert_eq!(fs::read_to_string(&main_path)?, installed);
    assert_eq!(fs::read_to_string(&manifest)?, manifest_before);

    fs::write(&main_path, format!("{installed}// user edit\n"))?;
    add_observability(&manifest, true)?;
    assert_eq!(
        fs::read_to_string(main_path)?,
        format!("{MAIN}// user edit\n")
    );
    Ok(())
}

#[test]
fn repeated_observability_installation_refuses_drifted_wiring()
-> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest) = observability_project()?;
    add_observability(&manifest, false)?;
    let main_path = directory.path().join("src/main.rs");
    let installed = fs::read_to_string(&main_path)?;
    let modified = installed.replace("LogLevel::Info", "LogLevel::Debug");
    fs::write(&main_path, &modified)?;
    let manifest_before = fs::read_to_string(&manifest)?;

    assert!(add_observability(&manifest, false).is_err());

    assert_eq!(fs::read_to_string(main_path)?, modified);
    assert_eq!(fs::read_to_string(manifest)?, manifest_before);
    Ok(())
}

#[test]
fn refuses_to_remove_modified_generated_logging_line() -> Result<(), Box<dyn std::error::Error>> {
    let (directory, manifest) = observability_project()?;
    add_observability(&manifest, false)?;
    let path = directory.path().join("src/main.rs");
    let installed = fs::read_to_string(&path)?;
    let modified = installed.replace("LogLevel::Info", "LogLevel::Debug");
    fs::write(&path, &modified)?;
    assert!(add_observability(&manifest, true).is_err());
    assert_eq!(fs::read_to_string(path)?, modified);
    Ok(())
}

#[test]
fn preserves_preexisting_logging_feature_on_remove() -> Result<(), Box<dyn std::error::Error>> {
    let existing = MANIFEST.replace(
        "features = [\"api\"]",
        "features = [\"api\", \"observability-logging\"]",
    );
    let (directory, manifest, _) = project(&existing, CONFIG)?;
    fs::write(directory.path().join("src/main.rs"), MAIN)?;
    add_observability(&manifest, false)?;
    add_observability(&manifest, true)?;
    assert_eq!(features(&manifest)?, vec!["api", "observability-logging"]);
    Ok(())
}

#[test]
fn supports_an_aliased_facade_dependency() -> Result<(), Box<dyn std::error::Error>> {
    let aliased = MANIFEST.replace("axvora = {", "framework = { package = \"axvora\",");
    let (directory, manifest, _) = project(&aliased, CONFIG)?;
    fs::write(
        directory.path().join("src/lib.rs"),
        LIB.replace("use axvora::{", "use framework::{"),
    )?;
    fs::write(directory.path().join("src/main.rs"), MAIN)?;
    add_observability(&manifest, false)?;
    assert!(
        fs::read_to_string(directory.path().join("src/main.rs"))?
            .contains("framework::observability::logging::init_logging")
    );
    let parsed: toml::Value = toml::from_str(&fs::read_to_string(manifest)?)?;
    assert!(
        parsed["dependencies"]["framework"]["features"]
            .as_array()
            .is_some_and(|features| features
                .iter()
                .any(|feature| feature.as_str() == Some("observability-logging")))
    );
    Ok(())
}
