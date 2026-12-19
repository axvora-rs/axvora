use std::{fs, path::PathBuf};

pub(crate) fn create_migration_files(
    name: &str,
    directory: &std::path::Path,
    reversible: bool,
) -> Result<Vec<PathBuf>, String> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        || !name.as_bytes()[0].is_ascii_lowercase()
    {
        return Err("migration name must start with a lowercase letter and contain only lowercase letters, digits, or underscores".into());
    }
    let version = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is earlier than the Unix epoch".to_owned())?
        .as_nanos();
    fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let up_path = directory.join(if reversible {
        format!("{version}_{name}.up.sql")
    } else {
        format!("{version}_{name}.sql")
    });
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&up_path)
        .map_err(|error| format!("{}: {error}", up_path.display()))?;
    drop(file);

    if !reversible {
        return Ok(vec![up_path]);
    }

    let down_path = directory.join(format!("{version}_{name}.down.sql"));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&down_path)
    {
        Ok(file) => {
            drop(file);
            Ok(vec![up_path, down_path])
        }
        Err(error) => {
            let cleanup = std::fs::remove_file(&up_path);
            let cleanup_note = cleanup
                .err()
                .map(|cleanup_error| {
                    format!("; could not remove {}: {cleanup_error}", up_path.display())
                })
                .unwrap_or_default();
            Err(format!("{}: {error}{cleanup_note}", down_path.display()))
        }
    }
}
