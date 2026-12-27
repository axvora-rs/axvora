use std::{
    fs,
    path::{Path, PathBuf},
};

use super::RecoveryJournal;
use crate::file_ops::{atomic_write_private, ensure_regular_file};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) fn journal_path(root: &Path) -> PathBuf {
    root.join(".axvora").join("composition-journal.json")
}

pub(super) fn key_path(journal: &Path) -> PathBuf {
    journal.with_file_name("composition-journal.key")
}

pub(super) fn load_or_create_key(root: &Path) -> Result<[u8; 32], String> {
    match load_existing_key(root) {
        Ok(key) => Ok(key),
        Err(error) if error.starts_with("missing journal key:") => {
            let mut key = [0_u8; 32];
            getrandom::fill(&mut key).map_err(|error| {
                format!("cannot create private composition journal key: {error}")
            })?;
            let encoded = key
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let path = root.join(".axvora").join("composition-journal.key");
            atomic_write_private(&path, &encoded)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            Ok(key)
        }
        Err(error) => Err(error),
    }
}

pub(super) fn load_existing_key(root: &Path) -> Result<[u8; 32], String> {
    let path = root.join(".axvora").join("composition-journal.key");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!(
                "refusing unsafe composition journal key path: {}",
                path.display()
            ));
        }
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("missing journal key: composition key was not found".to_owned());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if metadata.permissions().mode() & 0o077 != 0
            || metadata.uid() != nix::unistd::geteuid().as_raw()
        {
            return Err(format!(
                "composition journal key must be owner-only and owned by this user: {}",
                path.display()
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = metadata;
    let encoded =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if encoded.len() != 64 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "{}: composition journal key is invalid",
            path.display()
        ));
    }
    let mut key = [0_u8; 32];
    let (pairs, remainder) = encoded.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(format!(
            "{}: composition journal key is invalid",
            path.display()
        ));
    }
    for (index, pair) in pairs.iter().enumerate() {
        let hex = std::str::from_utf8(pair)
            .map_err(|_| format!("{}: composition journal key is invalid", path.display()))?;
        key[index] = u8::from_str_radix(hex, 16)
            .map_err(|_| format!("{}: composition journal key is invalid", path.display()))?;
    }
    Ok(key)
}

pub(super) fn read_journal(path: &Path, key: &[u8; 32]) -> Result<RecoveryJournal, String> {
    ensure_regular_file(path)?;
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("missing journal: no pending composition".to_owned());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let journal: RecoveryJournal = serde_json::from_str(&source).map_err(|error| {
        format!(
            "{}: composition journal is invalid; refusing recovery: {error}",
            path.display()
        )
    })?;
    verify_journal_integrity(&journal, key).map_err(|error| {
        format!(
            "{}: composition journal integrity check failed; refusing recovery: {error}",
            path.display()
        )
    })?;
    Ok(journal)
}

pub(super) fn write_journal(
    path: &Path,
    journal: &RecoveryJournal,
    key: &[u8; 32],
) -> Result<(), String> {
    let mut journal = journal.clone();
    journal.integrity = journal_integrity(&journal, key)?;
    let encoded = serde_json::to_string(&journal)
        .map_err(|error| format!("cannot serialize composition journal: {error}"))?;
    atomic_write_private(path, &encoded).map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn journal_integrity(
    journal: &RecoveryJournal,
    key: &[u8; 32],
) -> Result<String, String> {
    let mut unsigned = journal.clone();
    unsigned.integrity.clear();
    let encoded = serde_json::to_vec(&unsigned)
        .map_err(|error| format!("cannot serialize composition journal: {error}"))?;
    digest(key, &encoded)
}

pub(super) fn verify_journal_integrity(
    journal: &RecoveryJournal,
    key: &[u8; 32],
) -> Result<(), String> {
    let provided = decode_integrity(&journal.integrity)?;
    let mut unsigned = journal.clone();
    unsigned.integrity.clear();
    let encoded = serde_json::to_vec(&unsigned)
        .map_err(|error| format!("cannot serialize composition journal: {error}"))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|_| "cannot initialize composition journal fingerprint".to_owned())?;
    mac.update(&encoded);
    mac.verify_slice(&provided)
        .map_err(|_| "journal metadata was changed or corrupted".to_owned())
}

fn decode_integrity(encoded: &str) -> Result<[u8; 32], String> {
    if encoded.len() != 64 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("journal metadata was changed or corrupted".to_owned());
    }
    let (pairs, remainder) = encoded.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("journal metadata was changed or corrupted".to_owned());
    }
    let mut decoded = [0_u8; 32];
    for (index, pair) in pairs.iter().enumerate() {
        let high = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| "journal metadata was changed or corrupted".to_owned())?;
        let low = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| "journal metadata was changed or corrupted".to_owned())?;
        decoded[index] = ((high << 4) | low) as u8;
    }
    Ok(decoded)
}

pub(super) fn digest(key: &[u8; 32], contents: &[u8]) -> Result<String, String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|_| "cannot initialize composition journal fingerprint".to_owned())?;
    mac.update(contents);
    Ok(format!("{:x}", mac.finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal() -> RecoveryJournal {
        RecoveryJournal {
            version: 2,
            phase: super::super::JournalPhase::Applying,
            action: super::super::RecoveryAction::Module(
                super::super::ModuleRecovery::AuthenticationAdd {
                    owned_features: Vec::new(),
                },
            ),
            git_state: None,
            changes: Vec::new(),
            integrity: String::new(),
        }
    }

    #[test]
    fn journal_integrity_verifies_valid_and_rejects_tampered_mac() -> Result<(), String> {
        let key = [7_u8; 32];
        let mut signed = journal();
        signed.integrity = journal_integrity(&signed, &key)?;
        verify_journal_integrity(&signed, &key)?;

        let mut tampered = signed;
        let first = if tampered.integrity.starts_with('0') {
            '1'
        } else {
            '0'
        };
        tampered.integrity.replace_range(0..1, &first.to_string());
        assert!(verify_journal_integrity(&tampered, &key).is_err());
        Ok(())
    }

    #[test]
    fn journal_integrity_rejects_malformed_mac_encoding() {
        let mut malformed = journal();
        malformed.integrity = "not-a-mac".to_owned();
        assert!(verify_journal_integrity(&malformed, &[7_u8; 32]).is_err());
    }
}
