use std::{fs, path::Path};

#[cfg(unix)]
use super::process::wait_until_ready;
use super::{
    process::parse_listen_address,
    watch::{parse_ignore_paths, settle_changes, watched_extension, workspace_snapshot},
};

#[test]
fn listen_address_is_configurable_and_invalid_values_fail_closed() {
    assert_eq!(
        parse_listen_address(None).unwrap_or_else(|error| panic!("{error}")),
        "127.0.0.1:3000"
            .parse()
            .unwrap_or_else(|error| panic!("{error}"))
    );
    assert_eq!(
        parse_listen_address(Some("[::1]:4100")).unwrap_or_else(|error| panic!("{error}")),
        "[::1]:4100"
            .parse()
            .unwrap_or_else(|error| panic!("{error}"))
    );
    assert!(parse_listen_address(Some("not an address")).is_err());
}

#[test]
fn snapshot_watches_source_and_manifests_but_ignores_build_outputs_and_symlinks() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::create_dir_all(root.join("src")).unwrap_or_else(|error| panic!("{error}"));
    fs::create_dir_all(root.join("target/debug")).unwrap_or_else(|error| panic!("{error}"));
    fs::create_dir_all(root.join("dist")).unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("Cargo.toml"), "[package]").unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("target/debug/ignored.rs"), "ignored")
        .unwrap_or_else(|error| panic!("{error}"));
    fs::write(root.join("dist/ignored.rs"), "ignored").unwrap_or_else(|error| panic!("{error}"));

    let snapshot = workspace_snapshot(root, &[]).unwrap_or_else(|error| panic!("{error}"));

    assert!(snapshot.contains_key(&root.join("src/main.rs")));
    assert!(snapshot.contains_key(&root.join("Cargo.toml")));
    assert!(
        !snapshot
            .keys()
            .any(|path| path.starts_with(root.join("target")))
    );
    assert!(
        !snapshot
            .keys()
            .any(|path| path.starts_with(root.join("dist")))
    );
    assert!(!watched_extension(Path::new("README.md")));
}

#[test]
fn configured_ignore_paths_are_relative_and_confined_to_the_workspace() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory
        .path()
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize test root: {error}"));
    let ignored = parse_ignore_paths(&root, &["generated".into(), "src/snapshots".into()])
        .unwrap_or_else(|error| panic!("valid ignore paths: {error}"));
    assert_eq!(
        ignored,
        vec![root.join("generated"), root.join("src/snapshots")]
    );
    assert!(parse_ignore_paths(&root, &["../outside".into()]).is_err());
    assert!(parse_ignore_paths(&root, &["/tmp/outside".into()]).is_err());
    assert!(parse_ignore_paths(&root, &[".".into()]).is_err());
}

#[test]
fn workspace_snapshot_skips_configured_path_prefixes() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path();
    fs::create_dir_all(root.join("src")).unwrap_or_else(|error| panic!("create src: {error}"));
    fs::create_dir_all(root.join("generated/nested"))
        .unwrap_or_else(|error| panic!("create generated tree: {error}"));
    fs::write(root.join("src/main.rs"), "fn main() {}")
        .unwrap_or_else(|error| panic!("write source: {error}"));
    fs::write(root.join("generated/nested/out.rs"), "generated")
        .unwrap_or_else(|error| panic!("write generated source: {error}"));

    let snapshot = workspace_snapshot(root, &[root.join("generated")])
        .unwrap_or_else(|error| panic!("snapshot workspace: {error}"));

    assert!(snapshot.contains_key(&root.join("src/main.rs")));
    assert!(
        !snapshot
            .keys()
            .any(|path| path.starts_with(root.join("generated")))
    );
}

#[tokio::test]
async fn debounce_waits_until_the_workspace_is_quiet() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = directory.path().to_path_buf();
    fs::create_dir_all(root.join("src")).unwrap_or_else(|error| panic!("create src: {error}"));
    let source = root.join("src/main.rs");
    fs::write(&source, "before").unwrap_or_else(|error| panic!("write initial source: {error}"));
    let initial = workspace_snapshot(&root, &[]).unwrap_or_else(|error| panic!("{error}"));
    let writer_root = root.clone();
    let writer = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        fs::write(writer_root.join("src/main.rs"), "middle")
            .unwrap_or_else(|error| panic!("write first change: {error}"));
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        fs::write(writer_root.join("src/main.rs"), "final")
            .unwrap_or_else(|error| panic!("write last change: {error}"));
    });

    let settled = settle_changes(
        &root,
        initial,
        std::time::Duration::from_millis(5),
        std::time::Duration::from_millis(40),
        &[],
    )
    .await
    .unwrap_or_else(|error| panic!("wait for settled workspace: {error}"));
    writer
        .await
        .unwrap_or_else(|error| panic!("source writer task: {error}"));

    assert_eq!(settled.get(&source).map(|entry| entry.0), Some(5));
}

#[cfg(unix)]
#[tokio::test]
async fn readiness_fails_immediately_when_the_application_exits() {
    let mut child = tokio::process::Command::new("sh")
        .args(["-c", "exit 17"])
        .spawn()
        .unwrap_or_else(|error| panic!("start short-lived test process: {error}"));

    let error = match wait_until_ready(
        &mut child,
        "127.0.0.1:1"
            .parse()
            .unwrap_or_else(|error| panic!("{error}")),
        std::time::Duration::from_secs(5),
        "/health/ready",
    )
    .await
    {
        Ok(()) => panic!("an exited application cannot become ready"),
        Err(error) => error,
    };

    assert!(error.contains("exited before readiness"), "{error}");
}
