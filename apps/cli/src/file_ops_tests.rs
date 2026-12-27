use super::*;

#[test]
fn atomic_replacement_preserves_an_edit_made_before_final_rename()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("Cargo.toml");
    fs::write(&path, "planned-before")?;

    let error = write_atomic_with(
        &path,
        "planned-after",
        false,
        Some("planned-before"),
        || fs::write(&path, "developer-edit"),
    )
    .err()
    .ok_or("replacement must refuse content changed before rename")?;

    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(fs::read_to_string(&path)?, "developer-edit");
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[test]
fn conditional_removal_preserves_changed_content() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("security.rs");
    fs::write(&path, "developer-edit")?;

    let error = remove_file_if_unchanged(&path, "planned-before")
        .err()
        .ok_or("removal must refuse changed content")?;

    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(fs::read_to_string(path)?, "developer-edit");
    Ok(())
}

#[test]
fn partial_temporary_write_failure_preserves_original_and_cleans_up()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("Cargo.toml");
    fs::write(&path, "original manifest")?;

    let error = write_atomic_with_partial_write_failure(&path, "replacement manifest", 7)
        .err()
        .ok_or("injected storage failure unexpectedly succeeded")?;

    assert!(error.to_string().contains("simulated storage-full"));
    assert_eq!(fs::read_to_string(&path)?, "original manifest");
    assert_eq!(fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[cfg(unix)]
#[test]
fn atomic_replacement_keeps_temporary_contents_owner_only() -> Result<(), Box<dyn std::error::Error>>
{
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("config.toml");
    fs::write(&path, "before")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
    let mut temporary_mode = None;

    write_atomic_with(&path, "sensitive-after", false, None, || {
        let temporary = fs::read_dir(directory.path())?
            .filter_map(Result::ok)
            .find(|entry| entry.path() != path)
            .ok_or_else(|| std::io::Error::other("temporary file was not created"))?;
        temporary_mode = Some(temporary.metadata()?.permissions().mode() & 0o777);
        Ok(())
    })?;

    assert_eq!(temporary_mode, Some(0o600));
    assert_eq!(fs::read_to_string(&path)?, "sensitive-after");
    assert_eq!(fs::metadata(path)?.permissions().mode() & 0o777, 0o640);
    Ok(())
}
