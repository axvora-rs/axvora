use std::{fs, path::Path, process::Command};

#[test]
fn generated_resource_is_compiled_and_its_crud_tests_run() {
    let parent = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let target_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap_or_else(|| panic!("CLI must be nested in the AXVORA workspace"))
        .join("target");
    let output = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(["new", "workbench-demo", "--directory"])
        .arg(parent.path())
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("project generator should run: {error}"));
    assert!(
        output.status.success(),
        "project generation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let project = parent.path().join("workbench-demo");
    let dry_run = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(["resource", "scaffold", "accounts", "--dry-run"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("resource preview should run: {error}"));
    assert!(dry_run.status.success());
    let preview = String::from_utf8_lossy(&dry_run.stdout);
    assert!(preview.contains("src/resources/accounts.rs"));
    assert!(preview.contains("services/accounts/service.toml"));
    assert!(!preview.contains("Cargo.toml"));
    assert!(!project.join("src/resources/accounts.rs").exists());

    let scaffold = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(["resource", "scaffold", "accounts"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("resource scaffold should run: {error}"));
    assert!(
        scaffold.status.success(),
        "generated resource tests failed: {}\n{}",
        String::from_utf8_lossy(&scaffold.stdout),
        String::from_utf8_lossy(&scaffold.stderr)
    );
    assert!(
        String::from_utf8_lossy(&scaffold.stdout).contains("Generated and verified CRUD resource")
    );
    assert!(project.join("src/resources/accounts.rs").is_file());
    assert!(project.join("services/accounts/service.toml").is_file());
    assert!(project.join("Cargo.lock").is_file());

    let routes = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args(["api", "routes", "--json"])
        .current_dir(&project)
        .output()
        .unwrap_or_else(|error| panic!("route discovery should run: {error}"));
    assert!(
        routes.status.success(),
        "route discovery failed: {}",
        String::from_utf8_lossy(&routes.stderr)
    );
    let routes: serde_json::Value = serde_json::from_slice(&routes.stdout)
        .unwrap_or_else(|error| panic!("valid route JSON: {error}"));
    assert_eq!(routes.as_array().map(Vec::len), Some(5));
    assert!(routes.as_array().is_some_and(|routes| {
        routes
            .iter()
            .any(|route| route["method"] == "DELETE" && route["path"] == "/accounts/{id}")
    }));

    let history_dir = project.join(".axvora");
    fs::create_dir(&history_dir).unwrap_or_else(|error| panic!("create request history: {error}"));
    fs::write(
        history_dir.join("api-history.json"),
        r#"[
            {"id":"regression","method":"GET","url":null,"body":null,"status":404,"duration_ms":1,"response_bytes":0},
            {"id":"get-record","method":"GET","url":"http://127.0.0.1:3000/?token=must-not-leak","body":null,"status":200,"duration_ms":1,"response_bytes":0},
            {"id":"post-record","method":"POST","url":"http://127.0.0.1:3000/accounts","body":"{\"password\":\"must-not-leak\"}","status":201,"duration_ms":1,"response_bytes":0}
        ]"#,
    )
    .unwrap_or_else(|error| panic!("write synthetic request history: {error}"));
    fs::create_dir(project.join("fixtures"))
        .unwrap_or_else(|error| panic!("create fixtures: {error}"));
    fs::write(
        project.join("fixtures/account.json"),
        r#"{"name":"Sample"}"#,
    )
    .unwrap_or_else(|error| panic!("write sanitized request fixture: {error}"));
    fs::write(
        project.join("fixtures/created-account.json"),
        r#"{"id":1,"name":"Sample"}"#,
    )
    .unwrap_or_else(|error| panic!("write expected response fixture: {error}"));

    let failed_draft = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args([
            "api",
            "test-draft",
            "get-record",
            "--path",
            "/missing",
            "--expect-status",
            "200",
            "--confirm",
        ])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("failed test draft should run: {error}"));
    assert!(!failed_draft.status.success());
    assert!(!project.join("tests/api_request_get_record.rs").exists());

    let raw_body_without_fixture = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args([
            "api",
            "test-draft",
            "post-record",
            "--path",
            "/accounts",
            "--expect-status",
            "201",
            "--confirm",
        ])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("missing-fixture check should run: {error}"));
    assert!(!raw_body_without_fixture.status.success());
    assert!(
        String::from_utf8_lossy(&raw_body_without_fixture.stderr)
            .contains("supply a reviewed, sanitized --fixture-file")
    );
    assert!(!project.join("tests/api_request_post_record.rs").exists());

    for (id, path, status, extra) in [
        ("get-record", "/", "200", Vec::<&str>::new()),
        (
            "post-record",
            "/accounts",
            "201",
            vec![
                "--fixture-file",
                "fixtures/account.json",
                "--expect-json-file",
                "fixtures/created-account.json",
            ],
        ),
    ] {
        let mut args = vec![
            "api",
            "test-draft",
            id,
            "--path",
            path,
            "--expect-status",
            status,
        ];
        args.extend(extra);
        args.push("--confirm");
        let generated = Command::new(env!("CARGO_BIN_EXE_axvora"))
            .args(args)
            .current_dir(&project)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output()
            .unwrap_or_else(|error| panic!("request test generation should run: {error}"));
        assert!(
            generated.status.success(),
            "request test generation failed: {}\n{}",
            String::from_utf8_lossy(&generated.stdout),
            String::from_utf8_lossy(&generated.stderr)
        );
        assert!(
            String::from_utf8_lossy(&generated.stdout)
                .contains("Generated and verified API request test")
        );
    }

    let generated_get = fs::read_to_string(project.join("tests/api_request_get_record.rs"))
        .unwrap_or_else(|error| panic!("read generated GET test: {error}"));
    assert!(generated_get.contains("StatusCode::from_u16(200)"));
    assert!(!generated_get.contains("must-not-leak"));
    let generated_post = fs::read_to_string(project.join("tests/api_request_post_record.rs"))
        .unwrap_or_else(|error| panic!("read generated POST test: {error}"));
    assert!(generated_post.contains("StatusCode::from_u16(201)"));
    assert!(generated_post.contains(&format!("{:?}", r#"{"name":"Sample"}"#)));
    assert!(generated_post.contains(&format!("{:?}", r#"{"id":1,"name":"Sample"}"#)));
    assert!(!generated_post.contains("must-not-leak"));

    let preview = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args([
            "api",
            "test-draft",
            "regression",
            "--path",
            "/missing",
            "--expect-status",
            "200",
            "--dry-run",
            "--name",
            "missing_route",
        ])
        .current_dir(&project)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(preview.status.success(), "{preview:?}");
    let rendered = String::from_utf8_lossy(&preview.stdout);
    assert!(rendered.contains("// tests/api_request_missing_route.rs"));
    assert!(rendered.contains("StatusCode::from_u16(200)"));
    assert!(!project.join("tests/api_request_missing_route.rs").exists());
    let draft = Command::new(env!("CARGO_BIN_EXE_axvora"))
        .args([
            "api",
            "test-draft",
            "regression",
            "--path",
            "/missing",
            "--expect-status",
            "200",
            "--name",
            "missing_route",
            "--compile-only",
            "--confirm",
        ])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(draft.status.success(), "{draft:?}");
    let failed = Command::new(env!("CARGO"))
        .args(["test", "--locked", "--test", "api_request_missing_route"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stdout).contains("unexpected HTTP status"));
}
