use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

pub(super) fn copy_service_tree(source: &Path, destination: &Path) -> Result<(), String> {
    let entries = fs::read_dir(source).map_err(|error| format!("{}: {error}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let source_path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "target" | ".git" | "Cargo.toml" | "Cargo.lock"
        ) {
            continue;
        }
        let destination_path = destination.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", source_path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "refusing symlinked service entry: {}",
                source_path.display()
            ));
        }
        if file_type.is_dir() {
            fs::create_dir(&destination_path)
                .map_err(|error| format!("{}: {error}", destination_path.display()))?;
            copy_service_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            if is_sensitive_path(&source_path) {
                return Err(format!(
                    "refusing to copy credential or private-key file: {}",
                    source_path.display()
                ));
            }
            copy_regular_file(&source_path, &destination_path).map_err(|error| {
                format!(
                    "{} -> {}: {error}",
                    source_path.display(),
                    destination_path.display()
                )
            })?;
        } else {
            return Err(format!(
                "refusing unsupported service entry: {}",
                source_path.display()
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_service_tree(directory: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(
            name.as_ref(),
            "target" | ".git" | "Cargo.toml" | "Cargo.lock"
        ) {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "refusing symlinked service entry: {}",
                path.display()
            ));
        }
        if file_type.is_dir() {
            validate_service_tree(&path)?;
        } else if file_type.is_file()
            && (is_sensitive_path(&path)
                || is_sensitive_content(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?)
        {
            return Err(format!(
                "service contains a credential or private-key file that must be provisioned separately: {}",
                path.display()
            ));
        } else if !file_type.is_file() {
            return Err(format!(
                "refusing unsupported service entry: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn is_sensitive_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let components = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect::<Vec<_>>();
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".env"
            | ".netrc"
            | ".git-credentials"
            | ".npmrc"
            | ".pypirc"
            | "credentials"
            | "kubeconfig"
            | "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | "private_key"
            | "private.key"
            | "application_default_credentials.json"
            | "service-account.json"
            | "service_account.json"
            | "credentials.json"
            | "token.json"
            | "access_token"
            | "refresh_token"
    ) || name.starts_with(".env.")
        || name.ends_with(".credentials")
        || name.ends_with(".secrets")
        || matches!(
            extension.as_str(),
            "key" | "p12" | "pfx" | "p8" | "jks" | "keystore"
        )
        || has_component_sequence(&components, &[".docker", "config.json"])
        || has_component_sequence(&components, &[".kube", "config"])
        || has_component_sequence(&components, &[".config", "containers", "auth.json"])
        || has_component_sequence(&components, &[".config", "gh", "hosts.yml"])
        || has_component_sequence(&components, &[".azure", "accesstokens.json"])
        || has_component_sequence(&components, &[".aws", "sso", "cache"])
        || has_component_sequence(&components, &[".config", "gcloud", "legacy_credentials"])
}

fn copy_regular_file(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source_file = open_regular_file(source)?;
    let metadata = source_file.metadata()?;
    let mut destination_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let result = (|| {
        if copy_and_scan(&mut source_file, &mut destination_file, source.extension())? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "refusing to copy a credential or private-key file",
            ));
        }
        destination_file.set_permissions(metadata.permissions())?;
        destination_file.sync_all()
    })();
    if let Err(error) = result {
        drop(destination_file);
        return match fs::remove_file(destination) {
            Ok(()) => Err(error),
            Err(cleanup_error) if cleanup_error.kind() == io::ErrorKind::NotFound => Err(error),
            Err(cleanup_error) => Err(io::Error::other(format!(
                "{error}; failed to remove partial output {}: {cleanup_error}",
                destination.display()
            ))),
        };
    }
    Ok(())
}

fn is_sensitive_content(path: &Path) -> io::Result<bool> {
    let mut source = open_regular_file(path)?;
    copy_and_scan(&mut source, &mut io::sink(), path.extension())
}

fn open_regular_file(path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    let file = {
        use nix::{
            fcntl::{OFlag, open},
            sys::stat::Mode,
        };

        let descriptor = open(
            path,
            OFlag::O_RDONLY | OFlag::O_CLOEXEC | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK,
            Mode::empty(),
        )
        .map_err(|error| io::Error::from_raw_os_error(error as i32))?;
        File::from(descriptor)
    };
    #[cfg(not(unix))]
    let file = {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing symlinked service entry",
            ));
        }
        OpenOptions::new().read(true).open(path)?
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing non-regular service entry",
        ));
    }
    Ok(file)
}

fn copy_and_scan<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    extension: Option<&std::ffi::OsStr>,
) -> io::Result<bool> {
    const MAX_JSON_SCAN_BYTES: usize = 16 * 1024 * 1024;
    const MARKERS: [&[u8]; 6] = [
        b"-----begin private key-----",
        b"-----begin encrypted private key-----",
        b"-----begin rsa private key-----",
        b"-----begin ec private key-----",
        b"-----begin openssh private key-----",
        b"-----begin dsa private key-----",
    ];
    let extension = extension
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let scan_json = extension == "json";
    let mut found = [false; MARKERS.len()];
    let mut json = Vec::new();
    let mut tail = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        if scan_json {
            if json.len().saturating_add(count) > MAX_JSON_SCAN_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "JSON file exceeds the credential scanning limit",
                ));
            }
            json.extend_from_slice(&buffer[..count]);
        }
        let mut chunk = tail;
        chunk.extend_from_slice(&buffer[..count]);
        let lower = chunk.iter().map(u8::to_ascii_lowercase).collect::<Vec<_>>();
        for (index, marker) in MARKERS.iter().enumerate() {
            found[index] |= lower.windows(marker.len()).any(|window| window == *marker);
        }
        writer.write_all(&buffer[..count])?;
        let overlap = MARKERS.iter().map(|marker| marker.len()).max().unwrap_or(1) - 1;
        tail = lower[lower.len().saturating_sub(overlap)..].to_vec();
    }
    let sensitive_json = scan_json && is_service_account_credential(&json);
    let sensitive_pem = found.iter().any(|found| *found);
    Ok(sensitive_json || sensitive_pem)
}

fn is_service_account_credential(json: &[u8]) -> bool {
    fn contains_credential(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                let service_account = object.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("type")
                        && value
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case("service_account"))
                });
                let private_key = object.keys().any(|key| {
                    key.eq_ignore_ascii_case("private_key")
                        || key.eq_ignore_ascii_case("privatekey")
                });
                (service_account && private_key) || object.values().any(contains_credential)
            }
            serde_json::Value::Array(values) => values.iter().any(contains_credential),
            _ => false,
        }
    }

    serde_json::from_slice::<serde_json::Value>(json).is_ok_and(|value| contains_credential(&value))
}

fn has_component_sequence(components: &[String], sequence: &[&str]) -> bool {
    components.windows(sequence.len()).any(|window| {
        window
            .iter()
            .map(String::as_str)
            .eq(sequence.iter().copied())
    })
}

pub(super) fn ensure_directory(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("refusing unsafe directory: {}", path.display()));
    }
    Ok(())
}
