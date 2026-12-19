use std::{fs, io::Read, path::Path, process::Stdio};

use tokio::process::Command;

use super::{
    api::load_records,
    cli::ApiMethod,
    file_ops::write_new_file,
    output::{Signal, human_line, human_status},
};

const FIXTURE_LIMIT: usize = 1_048_576;

pub(super) async fn generate(root: &Path, args: &super::cli::TestDraftArgs) -> Result<(), String> {
    let request_id = args.id.as_str();
    let route_path = args.path.as_str();
    let fixture_path = args.fixture_file.as_deref();
    let expected_json_path = args.expect_json_file.as_deref();
    validate_request_id(request_id)?;
    validate_route_path(route_path)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let request = load_records(&root)?
        .into_iter()
        .find(|record| record.id == request_id)
        .ok_or_else(|| format!("API request `{request_id}` was not found in local history"))?;
    if request.body.is_some() && fixture_path.is_none() {
        return Err(
            "this history entry saved a request body; supply a reviewed, sanitized --fixture-file (the saved body is never copied)".to_owned(),
        );
    }
    let (package_name, manifest) = read_package_manifest(&root)?;
    validate_test_dependencies(&manifest)?;
    let lock_path = root.join("Cargo.lock");
    ensure_regular_file(&lock_path, "Cargo.lock")?;
    let library_path = root.join("src/lib.rs");
    let library = fs::read_to_string(&library_path)
        .map_err(|error| format!("{}: {error}", library_path.display()))?;
    if !library.contains("pub fn build_router()") {
        return Err(
            "this application does not expose the generated in-process test seam; create it with `axvora new`".to_owned(),
        );
    }
    let fixture = read_json_fixture(&root, fixture_path, "request")?;
    let expected_json = read_json_fixture(&root, expected_json_path, "expected response")?;
    if expected_json.is_some()
        && manifest
            .get("dependencies")
            .and_then(|dependencies| dependencies.get("serde_json"))
            .is_none()
    {
        return Err(
            "Cargo.toml must declare `serde_json` to assert an expected JSON response".to_owned(),
        );
    }

    let safe_id = match args.name.as_deref() {
        Some(name)
            if !name.is_empty()
                && name.len() <= 80
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') =>
        {
            name.to_owned()
        }
        Some(_) => {
            return Err("test name must be 1–80 ASCII letters, digits or underscores".into());
        }
        None => request_id.replace('-', "_"),
    };
    let test_target = format!("api_request_{safe_id}");
    let test_path = root.join("tests").join(format!("{test_target}.rs"));
    let mut source = test_source(
        &package_name.replace('-', "_"),
        request_id,
        request.method,
        route_path,
        args.expect_status,
        fixture.as_deref(),
        expected_json.as_deref(),
    );
    if manifest
        .get("dependencies")
        .and_then(|deps| deps.get("axvora-host"))
        .is_some()
    {
        source = source.replace("use axvora::axum::", "use axum::");
    }
    if args.sqlite {
        if !library.contains("pub async fn start_test()") {
            return Err(
                "SQLite lifecycle tests require a project created with new --sqlite".into(),
            );
        }
        source = source
            .replace("let app = ", "let (running, _directory) = ")
            .replace(
                "::build_router()?;",
                "::start_test().await?;\n    let app = running.router();",
            )
            .replace(
                "    let expected_status",
                "    running.shutdown().await?;\n    let expected_status",
            );
    }
    if args.dry_run {
        return super::output::stdout_text(&format!("// tests/{test_target}.rs\n{source}"));
    }
    if !args.confirm {
        return Err("writing a request test requires --confirm".into());
    }
    let created_tests_dir = ensure_test_directory(&root.join("tests"))?;
    if let Err(error) = write_new_file(&test_path, &source) {
        cleanup_tests_directory(&root.join("tests"), created_tests_dir);
        return Err(format!("{}: {error}", test_path.display()));
    }

    verify_test(
        &root,
        &test_target,
        &test_path,
        created_tests_dir,
        &source,
        args.compile_only,
    )
    .await
}

async fn verify_test(
    root: &Path,
    test_target: &str,
    test_path: &Path,
    created_tests_dir: bool,
    source: &str,
    compile_only: bool,
) -> Result<(), String> {
    let mut command = Command::new("cargo");
    if compile_only {
        command.arg("test").arg("--no-run");
        human_status(
            Signal::Info,
            "Compiling the generated request test without running it",
        );
    } else {
        command.arg("test");
        human_status(
            Signal::Info,
            "Compiling and running the generated request test",
        );
    }
    let output = command
        .kill_on_drop(true)
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .args(["--test", test_target, "--locked"])
        .current_dir(root)
        .env("CARGO_TERM_COLOR", "never")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await;
    let output = match output {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            emit_output(&output.stdout);
            emit_output(&output.stderr);
            rollback_test(test_path, &root.join("tests"), created_tests_dir, source)?;
            return Err(
                "generated request test did not compile or pass; the test file was removed"
                    .to_owned(),
            );
        }
        Err(error) => {
            rollback_test(test_path, &root.join("tests"), created_tests_dir, source)?;
            return Err(format!("failed to run generated request test: {error}"));
        }
    };
    emit_output(&output.stdout);
    let outcome = if compile_only {
        "compiled (not run)"
    } else {
        "verified"
    };
    human_status(
        Signal::Success,
        &format!(
            "Generated and {outcome} API request test at {}",
            test_path.strip_prefix(root).unwrap_or(test_path).display()
        ),
    );
    Ok(())
}

fn validate_request_id(request_id: &str) -> Result<(), String> {
    if request_id.is_empty()
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(
            "request IDs for test generation may contain only ASCII letters, digits, `-`, and `_`"
                .to_owned(),
        );
    }
    Ok(())
}

fn validate_route_path(route_path: &str) -> Result<(), String> {
    let uri: hyper::Uri = route_path
        .parse()
        .map_err(|error| format!("invalid route path: {error}"))?;
    if !route_path.starts_with('/')
        || route_path.starts_with("//")
        || uri.scheme().is_some()
        || uri.authority().is_some()
        || route_path.chars().any(char::is_control)
        || route_path.contains('#')
    {
        return Err("route path must be a local absolute path without a scheme, authority, fragment, or control characters".to_owned());
    }
    Ok(())
}

fn read_package_manifest(root: &Path) -> Result<(String, toml::Value), String> {
    let manifest_path = root.join("Cargo.toml");
    ensure_regular_file(&manifest_path, "Cargo.toml")?;
    let source = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let manifest: toml::Value =
        toml::from_str(&source).map_err(|error| format!("Cargo.toml is invalid: {error}"))?;
    let package_name = manifest
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            "run `axvora api test-draft` from an application package directory".to_owned()
        })?;
    Ok((package_name, manifest))
}

fn validate_test_dependencies(manifest: &toml::Value) -> Result<(), String> {
    let has_tower = manifest
        .get("dev-dependencies")
        .and_then(|dependencies| dependencies.get("tower"))
        .is_some();
    if !has_tower {
        return Err(
            "Cargo.toml must declare `tower` with its `util` feature to run in-process API tests"
                .to_owned(),
        );
    }
    if manifest
        .get("dependencies")
        .and_then(|dependencies| dependencies.get("tokio"))
        .is_none()
    {
        return Err("Cargo.toml must declare `tokio` to run in-process API tests".to_owned());
    }
    Ok(())
}

fn read_json_fixture(
    root: &Path,
    relative_path: Option<&Path>,
    label: &str,
) -> Result<Option<String>, String> {
    let Some(relative_path) = relative_path else {
        return Ok(None);
    };
    let path = if relative_path.is_absolute() {
        relative_path.to_path_buf()
    } else {
        root.join(relative_path)
    };
    ensure_regular_file(&path, label)?;
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .take((FIXTURE_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() > FIXTURE_LIMIT {
        return Err(format!(
            "{label} JSON fixture exceeds the {FIXTURE_LIMIT} byte limit"
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not valid JSON: {error}", path.display()))?;
    serde_json::to_string(&value)
        .map(Some)
        .map_err(|error| format!("failed to normalize {label} JSON fixture: {error}"))
}

fn ensure_regular_file(path: &Path, label: &str) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("refusing unsafe {label} file: {}", path.display()));
    }
    Ok(())
}

fn ensure_test_directory(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(format!(
            "refusing unsafe test directory: {}",
            path.display()
        )),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
            Ok(true)
        }
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn cleanup_tests_directory(path: &Path, created: bool) {
    if created {
        let _ = fs::remove_dir(path);
    }
}

fn rollback_test(
    test_path: &Path,
    tests_dir: &Path,
    created_tests_dir: bool,
    generated_source: &str,
) -> Result<(), String> {
    match fs::symlink_metadata(test_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!(
                "refusing to remove changed or unsafe generated test {}",
                test_path.display()
            ));
        }
        Ok(_) => {
            let current =
                fs::read(test_path).map_err(|error| format!("{}: {error}", test_path.display()))?;
            if current != generated_source.as_bytes() {
                return Err(format!(
                    "generated test {} changed while verification ran; preserved it",
                    test_path.display()
                ));
            }
            fs::remove_file(test_path).map_err(|error| {
                format!(
                    "failed to remove unverified test {}: {error}",
                    test_path.display()
                )
            })?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", test_path.display())),
    }
    cleanup_tests_directory(tests_dir, created_tests_dir);
    Ok(())
}

fn emit_output(output: &[u8]) {
    let text = String::from_utf8_lossy(output);
    if !text.trim().is_empty() {
        human_line(text.trim_end());
    }
}

fn test_source(
    crate_name: &str,
    request_id: &str,
    method: ApiMethod,
    route_path: &str,
    expected_status: u16,
    fixture: Option<&str>,
    expected_json: Option<&str>,
) -> String {
    let body = fixture.map_or_else(
        || "Body::empty()".to_owned(),
        |body| format!("Body::from({body:?})"),
    );
    let content_type = fixture.map_or_else(String::new, |_| {
        ".header(\"content-type\", \"application/json\")".to_owned()
    });
    let body_import = if expected_json.is_some() {
        "body::{to_bytes, Body}"
    } else {
        "body::Body"
    };
    let body_assertion = expected_json.map_or_else(String::new, |expected| {
        format!(
            "\n    let response_body = to_bytes(response.into_body(), {FIXTURE_LIMIT}).await?;\n    let actual: serde_json::Value = serde_json::from_slice(&response_body)?;\n    let expected: serde_json::Value = serde_json::from_str({expected:?})?;\n    assert!(actual == expected, \"response JSON differed from the explicit expectation\");"
        )
    });
    format!(
        "// Generated from request metadata `{request_id}`. Review fixtures before committing.\nuse axvora::axum::{{{body_import}, http::{{Request, StatusCode}}}};\nuse tower::ServiceExt;\n\n#[tokio::test]\nasync fn captured_request_matches_explicit_expectations() -> Result<(), Box<dyn std::error::Error>> {{\n    let app = {crate_name}::build_router()?;\n    let request = Request::builder()\n        .method({:?})\n        .uri({route_path:?}){content_type}\n        .body({body})?;\n    let response = app.oneshot(request).await?;\n    let expected_status = StatusCode::from_u16({expected_status})?;\n    assert_eq!(response.status(), expected_status, \"unexpected HTTP status\");{body_assertion}\n    Ok(())\n}}\n",
        method.as_str()
    )
}

#[cfg(test)]
mod tests;
