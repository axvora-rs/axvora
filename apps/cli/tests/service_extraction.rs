use std::{fs, process::Command};

#[test]
fn service_extraction_plan_and_confirmed_extraction() -> Result<(), Box<dyn std::error::Error>> {
    let framework_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or("workspace root exists")?;
    let workspace = tempfile::tempdir()?;
    let workspace_root = workspace.path();
    fs::write(
        workspace_root.join("Cargo.toml"),
        "[workspace]\nresolver = '2'\nmembers = []\n[workspace.package]\nversion = '0.1.0'\nedition = '2024'\nlicense = 'Apache-2.0'\nrust-version = '1.94'\n[workspace.dependencies]\nasync-trait = '0.1'\n",
    )?;
    fs::write(
        workspace_root.join("axvora.toml"),
        "[application]\nname = 'axvora'\nenvironment = 'test'\n[services.catalog]\nenabled = true\n",
    )?;
    let service = workspace_root.join("services/catalog");
    fs::create_dir_all(service.join("src"))?;
    fs::write(
        service.join("service.toml"),
        include_str!("fixtures/service.toml"),
    )?;
    fs::write(
        service.join("src/lib.rs"),
        include_str!("fixtures/service-lib.rs"),
    )?;
    fs::write(
        service.join("Cargo.toml"),
        format!(
            "[package]\nname = 'axvora-service-catalog'\nversion.workspace = true\nedition.workspace = true\nlicense.workspace = true\nrust-version.workspace = true\n[dependencies]\nasync-trait.workspace = true\naxvora = {{ path = {:?} }}\n[lints]\nworkspace = true\n",
            framework_root.join("crates/axvora").to_string_lossy()
        ),
    )?;

    let output_parent = tempfile::tempdir()?;
    let extracted_output = output_parent.path().join("extracted_catalog");

    let plan_output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .current_dir(workspace_root)
        .args(["service", "extract", "--dry-run", "--output"])
        .arg(&extracted_output)
        .arg("catalog")
        .output()?;
    assert!(
        plan_output.status.success(),
        "dry-run extract should succeed: {}",
        String::from_utf8_lossy(&plan_output.stderr)
    );
    let plan_stdout = String::from_utf8_lossy(&plan_output.stdout);
    assert!(plan_stdout.contains("plan"));
    assert!(
        !extracted_output.exists(),
        "dry-run must not create output directory"
    );

    let unconfirmed_output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .current_dir(workspace_root)
        .args(["service", "extract", "--output"])
        .arg(&extracted_output)
        .arg("catalog")
        .output()?;
    assert!(unconfirmed_output.status.success());
    let unconfirmed_stdout = String::from_utf8_lossy(&unconfirmed_output.stdout);
    assert!(unconfirmed_stdout.contains("--confirm"));
    assert!(
        !extracted_output.exists(),
        "unconfirmed extract must not create output directory"
    );

    let confirm_output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .current_dir(workspace_root)
        .args(["service", "extract", "--confirm", "--output"])
        .arg(&extracted_output)
        .arg("catalog")
        .output()?;
    assert!(
        confirm_output.status.success(),
        "confirmed extract should succeed: {}",
        String::from_utf8_lossy(&confirm_output.stderr)
    );
    assert!(extracted_output.join("Cargo.toml").is_file());
    assert!(extracted_output.join("axvora.toml").is_file());
    assert!(extracted_output.join("service.toml").is_file());
    assert!(extracted_output.join("src/lib.rs").is_file());
    assert!(
        extracted_output
            .join("src/bin/axvora-extracted.rs")
            .is_file()
    );

    let remove_unconfirmed = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .current_dir(workspace_root)
        .args(["service", "remove", "catalog"])
        .output()?;
    assert!(
        remove_unconfirmed.status.success(),
        "unconfirmed removal failed: {}",
        String::from_utf8_lossy(&remove_unconfirmed.stderr)
    );
    let stdout = String::from_utf8_lossy(&remove_unconfirmed.stdout);
    assert!(stdout.contains("plan"));
    assert!(stdout.contains("--confirm"));
    assert!(
        service.join("src/lib.rs").is_file(),
        "source must be preserved"
    );

    Ok(())
}
