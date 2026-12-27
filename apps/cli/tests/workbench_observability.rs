use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

#[path = "workbench_support/mod.rs"]
mod support;

use support::{ChildGuard, free_address, request_after_startup, workspace_target};

#[test]
fn generated_observability_composition_emits_structured_logs() {
    let workspace = tempfile::tempdir().unwrap_or_else(|error| panic!("create fixture: {error}"));
    let target_dir = workspace_target();
    let project = workspace.path().join("workbench-observability");
    let cli = env!("CARGO_BIN_EXE_axvora");
    let generated = Command::new(cli)
        .args(["new", "workbench-observability", "--directory"])
        .arg(workspace.path())
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("generate observability fixture: {error}"));
    assert!(
        generated.status.success(),
        "project generation failed: {}",
        String::from_utf8_lossy(&generated.stderr)
    );

    add_tracing_dependency(&project.join("Cargo.toml"));
    let installed = Command::new(cli)
        .args(["add", "observability", "--manifest"])
        .arg(project.join("Cargo.toml"))
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("compose structured logging: {error}"));
    assert!(
        installed.status.success(),
        "observability composition failed: {}",
        String::from_utf8_lossy(&installed.stderr)
    );

    let manifest = project.join("Cargo.toml");
    let main = project.join("src/main.rs");
    let manifest_before_repeat = fs::read(&manifest)
        .unwrap_or_else(|error| panic!("read manifest before repeated install: {error}"));
    let main_before_repeat = fs::read(&main)
        .unwrap_or_else(|error| panic!("read main before repeated install: {error}"));
    let repeated = Command::new(cli)
        .args(["add", "observability", "--manifest"])
        .arg(&manifest)
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("repeat structured logging composition: {error}"));
    assert!(
        repeated.status.success(),
        "verified observability repeat failed: {}",
        String::from_utf8_lossy(&repeated.stderr)
    );
    assert_eq!(
        fs::read(&manifest)
            .unwrap_or_else(|error| panic!("read manifest after repeated install: {error}")),
        manifest_before_repeat
    );
    assert_eq!(
        fs::read(&main).unwrap_or_else(|error| panic!("read main after repeated install: {error}")),
        main_before_repeat
    );

    add_log_probe(&main);
    let build = Command::new("cargo")
        .args(["build", "--offline"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("build observable application: {error}"));
    assert!(
        build.status.success(),
        "observable application build failed:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let address = free_address();
    let log_path = workspace.path().join("application.log");
    let log_file =
        fs::File::create(&log_path).unwrap_or_else(|error| panic!("create log capture: {error}"));
    let mut child = ChildGuard(
        Command::new(target_dir.join("debug/workbench-observability"))
            .current_dir(&project)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", address.to_string())
            .stdout(Stdio::from(
                log_file
                    .try_clone()
                    .unwrap_or_else(|error| panic!("clone log capture: {error}")),
            ))
            .stderr(Stdio::from(log_file))
            .spawn()
            .unwrap_or_else(|error| panic!("start observable application: {error}")),
    );
    let response = request_after_startup(&mut child.0, address, "GET", "/", None);
    child.stop();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let logs = fs::read_to_string(log_path)
        .unwrap_or_else(|error| panic!("read structured log capture: {error}"));
    assert!(
        logs.contains("AXVORA_OBSERVABILITY_ACCEPTANCE"),
        "generated logging initialization did not emit the probe event: {logs}"
    );
    assert!(
        logs.lines()
            .any(|line| line.starts_with('{') && line.ends_with('}')),
        "log output should use the configured structured JSON format: {logs}"
    );

    let removed = Command::new(cli)
        .args(["add", "observability", "--remove", "--manifest"])
        .arg(project.join("Cargo.toml"))
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("remove structured logging: {error}"));
    assert!(
        removed.status.success(),
        "observability removal failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    let main_after_removal = fs::read_to_string(project.join("src/main.rs"))
        .unwrap_or_else(|error| panic!("read main after observability removal: {error}"));
    assert!(main_after_removal.contains("AXVORA_OBSERVABILITY_ACCEPTANCE"));
    assert!(!main_after_removal.contains("axvora:observability-logging"));
    let rebuilt = Command::new("cargo")
        .args(["build", "--offline"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("rebuild after observability removal: {error}"));
    assert!(
        rebuilt.status.success(),
        "application rebuild after observability removal failed:\n{}",
        String::from_utf8_lossy(&rebuilt.stderr)
    );
    let address = free_address();
    let second_log_path = workspace.path().join("application-after-removal.log");
    let second_log = fs::File::create(&second_log_path)
        .unwrap_or_else(|error| panic!("create post-removal log capture: {error}"));
    let mut child = ChildGuard(
        Command::new(target_dir.join("debug/workbench-observability"))
            .current_dir(&project)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", address.to_string())
            .stdout(Stdio::from(second_log.try_clone().unwrap_or_else(
                |error| panic!("clone post-removal log capture: {error}"),
            )))
            .stderr(Stdio::from(second_log))
            .spawn()
            .unwrap_or_else(|error| panic!("start after observability removal: {error}")),
    );
    let response = request_after_startup(&mut child.0, address, "GET", "/", None);
    child.stop();
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "application stopped working after logging removal: {response}"
    );
    let logs = fs::read_to_string(second_log_path)
        .unwrap_or_else(|error| panic!("read post-removal log capture: {error}"));
    assert!(
        !logs.contains("AXVORA_OBSERVABILITY_ACCEPTANCE"),
        "removed logging feature still captured application events: {logs}"
    );
}

fn add_tracing_dependency(manifest: &Path) {
    let contents = fs::read_to_string(manifest)
        .unwrap_or_else(|error| panic!("read generated manifest: {error}"));
    let updated = contents.replacen(
        "\n[dev-dependencies]",
        "\ntracing = \"0.1\"\n\n[dev-dependencies]",
        1,
    );
    assert_ne!(
        contents, updated,
        "generated manifest has no dependency section"
    );
    fs::write(manifest, updated)
        .unwrap_or_else(|error| panic!("add fixture logging dependency: {error}"));
}

fn add_log_probe(main: &Path) {
    let contents =
        fs::read_to_string(main).unwrap_or_else(|error| panic!("read generated main: {error}"));
    let marker = "// axvora:observability-logging\n";
    let Some((before, after)) = contents.split_once(marker) else {
        panic!("generated logging marker is missing");
    };
    let updated = format!(
        "{before}{marker}    tracing::info!(event = \"acceptance\", \"AXVORA_OBSERVABILITY_ACCEPTANCE\");\n{after}"
    );
    fs::write(main, updated)
        .unwrap_or_else(|error| panic!("add application-owned log probe: {error}"));
}
