use super::{application_info, read_toml};
use std::fs;

#[test]
fn missing_optional_metadata_is_distinct_from_read_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    assert!(read_toml(&root.path().join("missing.toml"))?.is_none());

    let path = root.path().join("Cargo.toml");
    fs::create_dir(&path)?;
    let error = match read_toml(&path) {
        Ok(_) => return Err("a directory is an I/O failure, not absent metadata".into()),
        Err(error) => error,
    };
    assert!(error.contains("Cargo.toml"), "{error}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn unreadable_optional_metadata_is_not_treated_as_missing() -> Result<(), Box<dyn std::error::Error>>
{
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir()?;
    let path = root.path().join("Cargo.toml");
    fs::write(&path, "[package]\nname = \"app\"\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o0))?;
    let result = read_toml(&path);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;

    if nix::unistd::geteuid().as_raw() != 0 {
        let error = match result {
            Ok(_) => return Err("unreadable metadata was treated as absent or valid".into()),
            Err(error) => error,
        };
        assert!(error.contains("Cargo.toml"), "{error}");
    }
    Ok(())
}

#[test]
fn malformed_application_metadata_fails_instead_of_falling_back()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("axvora.toml"), "[application\n")?;
    let error = match application_info(root.path()) {
        Ok(_) => {
            return Err(
                "invalid app metadata must not become an unrelated OpenAPI title/version".into(),
            );
        }
        Err(error) => error,
    };
    assert!(error.contains("axvora.toml: invalid TOML"), "{error}");
    Ok(())
}

#[test]
fn missing_application_metadata_uses_existing_cargo_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = \"billing-api\"\nversion = \"1.2.3\"\n",
    )?;
    let (title, version) = application_info(root.path())?;
    assert_eq!(title, "AXVORA API");
    assert_eq!(version, "1.2.3");
    Ok(())
}
