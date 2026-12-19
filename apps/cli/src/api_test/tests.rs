use std::{fs, path::Path};

use super::{
    read_json_fixture, rollback_test, test_source, validate_request_id, validate_route_path,
};
use crate::cli::ApiMethod;

#[test]
fn route_paths_reject_absolute_urls_authorities_and_fragments() {
    assert!(validate_route_path("/accounts?active=true").is_ok());
    assert!(validate_route_path("https://example.test/accounts").is_err());
    assert!(validate_route_path("//example.test/accounts").is_err());
    assert!(validate_route_path("/accounts#fragment").is_err());
}

#[test]
fn request_ids_cannot_escape_the_generated_tests_directory() {
    assert!(validate_request_id("request-123_a").is_ok());
    assert!(validate_request_id("../../escape").is_err());
    assert!(validate_request_id("request\nmalformed").is_err());
}

#[test]
fn generated_source_uses_explicit_fixtures_without_saved_request_secrets() {
    let source = test_source(
        "sample_app",
        "safe-id",
        ApiMethod::Post,
        "/accounts",
        201,
        Some(r#"{"name":"Example"}"#),
        Some(r#"{"id":1,"name":"Example"}"#),
    );
    assert!(source.contains("sample_app::build_router()?"));
    assert!(source.contains("StatusCode::from_u16(201)"));
    assert!(source.contains(&format!("{:?}", r#"{"name":"Example"}"#)));
    assert!(source.contains(&format!("{:?}", r#"{"id":1,"name":"Example"}"#)));
    assert!(!source.contains("password"));
}

#[test]
fn fixtures_must_be_regular_bounded_json_files() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    fs::write(directory.path().join("fixture.json"), r#"{"safe":true}"#)
        .unwrap_or_else(|error| panic!("write fixture: {error}"));
    fs::write(directory.path().join("invalid.json"), "not-json")
        .unwrap_or_else(|error| panic!("write invalid fixture: {error}"));

    let fixture = read_json_fixture(directory.path(), Some(Path::new("fixture.json")), "request")
        .unwrap_or_else(|error| panic!("read JSON fixture: {error}"));
    assert_eq!(fixture.as_deref(), Some(r#"{"safe":true}"#));
    assert!(
        read_json_fixture(directory.path(), Some(Path::new("invalid.json")), "request").is_err()
    );

    fs::write(
        directory.path().join("oversized.json"),
        vec![b' '; super::FIXTURE_LIMIT + 1],
    )
    .unwrap_or_else(|error| panic!("write oversized fixture: {error}"));
    assert!(
        read_json_fixture(
            directory.path(),
            Some(Path::new("oversized.json")),
            "request"
        )
        .is_err()
    );
}

#[test]
fn rollback_preserves_test_files_changed_during_verification() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let tests_dir = directory.path().join("tests");
    fs::create_dir(&tests_dir).unwrap_or_else(|error| panic!("create test directory: {error}"));
    let test_path = tests_dir.join("generated.rs");
    fs::write(&test_path, "user edit")
        .unwrap_or_else(|error| panic!("write concurrent edit: {error}"));

    let error = match rollback_test(&test_path, &tests_dir, true, "generated") {
        Ok(()) => panic!("concurrent edits must be preserved"),
        Err(error) => error,
    };

    assert!(error.contains("preserved it"), "{error}");
    assert_eq!(
        fs::read_to_string(&test_path)
            .unwrap_or_else(|error| panic!("read preserved edit: {error}")),
        "user edit"
    );
}

#[test]
fn rollback_removes_only_the_unmodified_generated_test() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let tests_dir = directory.path().join("tests");
    fs::create_dir(&tests_dir).unwrap_or_else(|error| panic!("create test directory: {error}"));
    let test_path = tests_dir.join("generated.rs");
    fs::write(&test_path, "generated")
        .unwrap_or_else(|error| panic!("write generated test: {error}"));

    rollback_test(&test_path, &tests_dir, true, "generated")
        .unwrap_or_else(|error| panic!("remove unverified generated test: {error}"));

    assert!(!test_path.exists());
    assert!(!tests_dir.exists());
}

#[cfg(unix)]
#[test]
fn fixture_symlinks_are_rejected() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    fs::write(directory.path().join("source.json"), "{}")
        .unwrap_or_else(|error| panic!("write source fixture: {error}"));
    std::os::unix::fs::symlink(
        directory.path().join("source.json"),
        directory.path().join("linked.json"),
    )
    .unwrap_or_else(|error| panic!("create fixture symlink: {error}"));
    assert!(
        read_json_fixture(directory.path(), Some(Path::new("linked.json")), "request").is_err()
    );
}
