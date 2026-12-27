use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[path = "workbench_support/mod.rs"]
mod support;

use support::{ChildGuard, free_address, request_after_startup, workspace_target};

#[test]
fn generated_auth_composition_enforces_explicit_route_policies() {
    let workspace = tempfile::tempdir().unwrap_or_else(|error| panic!("create fixture: {error}"));
    let target_dir = workspace_target();
    let cli = env!("CARGO_BIN_EXE_axvora");
    let generated = Command::new(cli)
        .args(["new", "workbench-auth", "--directory"])
        .arg(workspace.path())
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("generate authentication fixture: {error}"));
    assert!(
        generated.status.success(),
        "project generation failed: {}",
        String::from_utf8_lossy(&generated.stderr)
    );

    let project = workspace.path().join("workbench-auth");
    assert!(
        project.join("Cargo.toml").is_file(),
        "generated manifest missing"
    );
    assert!(
        project.join("axvora.toml").is_file(),
        "generated config missing"
    );
    let installed = Command::new(cli)
        .args(["add", "auth", "--file"])
        .arg(project.join("axvora.toml"))
        .arg("--manifest")
        .arg(project.join("Cargo.toml"))
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("compose authentication: {error}"));
    assert!(
        installed.status.success(),
        "authentication composition failed: {}",
        String::from_utf8_lossy(&installed.stderr)
    );

    let manifest = project.join("Cargo.toml");
    let library = project.join("src/lib.rs");
    let security = project.join("src/security.rs");
    let before_repeat = [
        std::fs::read(&manifest)
            .unwrap_or_else(|error| panic!("read manifest before repeat: {error}")),
        std::fs::read(&library)
            .unwrap_or_else(|error| panic!("read library before repeat: {error}")),
        std::fs::read(&security)
            .unwrap_or_else(|error| panic!("read security source before repeat: {error}")),
    ];
    let repeated = Command::new(cli)
        .args(["add", "auth", "--file"])
        .arg(project.join("axvora.toml"))
        .arg("--manifest")
        .arg(&manifest)
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("repeat authentication composition: {error}"));
    assert!(
        repeated.status.success(),
        "verified authentication repeat failed: {}",
        String::from_utf8_lossy(&repeated.stderr)
    );
    assert_eq!(
        std::fs::read(&manifest)
            .unwrap_or_else(|error| panic!("read manifest after repeat: {error}")),
        before_repeat[0]
    );
    assert_eq!(
        std::fs::read(&library)
            .unwrap_or_else(|error| panic!("read library after repeat: {error}")),
        before_repeat[1]
    );
    assert_eq!(
        std::fs::read(&security)
            .unwrap_or_else(|error| panic!("read security source after repeat: {error}")),
        before_repeat[2]
    );

    let build = Command::new("cargo")
        .args(["build", "--offline"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("build authenticated application: {error}"));
    assert!(
        build.status.success(),
        "authenticated application build failed:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let executable = target_dir.join("debug/workbench-auth");
    let mut missing_key = Command::new(&executable)
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("AXVORA_ENV", "development")
        .env("AXVORA_LISTEN_ADDR", free_address().to_string())
        .env_remove("AXVORA_API_KEY")
        .env_remove("AXVORA_AUTH_ALLOWED_ROUTES")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|error| panic!("start application without auth configuration: {error}"));
    let deadline = Instant::now() + Duration::from_secs(2);
    let status = loop {
        if let Some(status) = missing_key
            .try_wait()
            .unwrap_or_else(|error| panic!("check missing-key startup: {error}"))
        {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "application unexpectedly started without AXVORA_API_KEY"
        );
        thread::sleep(Duration::from_millis(25));
    };
    assert!(!status.success(), "missing API key must fail startup");

    let mut invalid_policies = ["GET", "TRACE /", "GET /../admin", "GET /%2e%2e/admin"]
        .map(str::to_owned)
        .to_vec();
    invalid_policies.push(
        std::iter::repeat_n("GET /", 257)
            .collect::<Vec<_>>()
            .join(";"),
    );
    for policy in invalid_policies {
        let invalid_policy = Command::new(&executable)
            .current_dir(&project)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", free_address().to_string())
            .env("AXVORA_API_KEY", "runtime-acceptance-key")
            .env("AXVORA_AUTH_ALLOWED_ROUTES", &policy)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap_or_else(|error| panic!("start application with invalid route policy: {error}"));
        assert!(
            !invalid_policy.success(),
            "invalid authorization policy must fail startup"
        );
    }

    let default_deny_address = free_address();
    let mut default_deny = ChildGuard(
        Command::new(&executable)
            .current_dir(&project)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", default_deny_address.to_string())
            .env("AXVORA_API_KEY", "runtime-acceptance-key")
            .env_remove("AXVORA_AUTH_ALLOWED_ROUTES")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("start application with default-deny policy: {error}")),
    );
    let default_response = request_after_startup(
        &mut default_deny.0,
        default_deny_address,
        "GET",
        "/",
        Some("runtime-acceptance-key"),
    );
    default_deny.stop();
    assert!(
        default_response.starts_with("HTTP/1.1 403"),
        "no route policy must deny a valid key by default: {default_response}"
    );

    let address = free_address();
    let mut child = ChildGuard(
        Command::new(executable)
            .current_dir(&project)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", address.to_string())
            .env("AXVORA_API_KEY", "runtime-acceptance-key")
            .env("AXVORA_AUTH_ALLOWED_ROUTES", "GET /")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("start authenticated application: {error}")),
    );
    let anonymous = request_after_startup(&mut child.0, address, "GET", "/", None);
    assert!(
        anonymous.starts_with("HTTP/1.1 401"),
        "requests without a bearer token must be challenged: {anonymous}"
    );
    let allowed = request_after_startup(
        &mut child.0,
        address,
        "GET",
        "/",
        Some("runtime-acceptance-key"),
    );
    assert!(
        allowed.starts_with("HTTP/1.1 200") && allowed.contains("workbench-auth is running"),
        "an explicitly allowed request with a valid key should reach the handler: {allowed}"
    );
    let wrong_key = request_after_startup(&mut child.0, address, "GET", "/", Some("wrong-key"));
    assert!(
        wrong_key.starts_with("HTTP/1.1 401"),
        "unknown bearer keys must be challenged: {wrong_key}"
    );
    let denied_path = request_after_startup(
        &mut child.0,
        address,
        "GET",
        "/missing",
        Some("runtime-acceptance-key"),
    );
    assert!(
        denied_path.starts_with("HTTP/1.1 403"),
        "a valid key must not access an unlisted path: {denied_path}"
    );
    let denied_method = request_after_startup(
        &mut child.0,
        address,
        "POST",
        "/",
        Some("runtime-acceptance-key"),
    );
    assert!(
        denied_method.starts_with("HTTP/1.1 403"),
        "a valid key must not use an unlisted method: {denied_method}"
    );
    child.stop();

    let removed = Command::new(cli)
        .args(["add", "auth", "--remove", "--allow-public-routes", "--file"])
        .arg(project.join("axvora.toml"))
        .arg("--manifest")
        .arg(project.join("Cargo.toml"))
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("remove authentication explicitly: {error}"));
    assert!(
        removed.status.success(),
        "confirmed authentication removal failed: {}",
        String::from_utf8_lossy(&removed.stderr)
    );
    let rebuilt = Command::new("cargo")
        .args(["build", "--offline"])
        .current_dir(&project)
        .env("CARGO_TARGET_DIR", &target_dir)
        .output()
        .unwrap_or_else(|error| panic!("rebuild after confirmed removal: {error}"));
    assert!(
        rebuilt.status.success(),
        "application rebuild after confirmed removal failed:\n{}",
        String::from_utf8_lossy(&rebuilt.stderr)
    );
    let address = free_address();
    let mut public_app = ChildGuard(
        Command::new(target_dir.join("debug/workbench-auth"))
            .current_dir(&project)
            .env("AXVORA_ENV", "development")
            .env("AXVORA_LISTEN_ADDR", address.to_string())
            .env_remove("AXVORA_API_KEY")
            .env_remove("AXVORA_AUTH_ALLOWED_ROUTES")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("start after confirmed auth removal: {error}")),
    );
    let public_response = request_after_startup(&mut public_app.0, address, "GET", "/", None);
    assert!(
        public_response.starts_with("HTTP/1.1 200"),
        "confirmed auth removal should remove the guard: {public_response}"
    );
    public_app.stop();
}
