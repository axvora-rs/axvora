mod paths;
mod storage;
mod undo;

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    git_snapshot::{GitSnapshot, GitSnapshotState},
    transaction::ProjectLock,
};
use crate::file_ops::{atomic_write_if_unchanged, remove_file_if_unchanged, write_new_file};
use serde::{Deserialize, Serialize};
use storage::{
    digest, journal_path, key_path, load_existing_key, load_or_create_key, read_journal,
    write_journal,
};

const JOURNAL_VERSION: u8 = 2;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct CargoFeatureBaseline {
    pub(crate) dependency_was_string: bool,
    pub(crate) features_field_existed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DatabaseAddRecovery {
    pub(crate) database_name: String,
    pub(crate) provider: String,
    pub(crate) facade_dependency: String,
    pub(crate) service: Option<String>,
    pub(crate) database_added: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) ownership_marker_added: bool,
    pub(crate) database_table_added: bool,
    pub(crate) service_reference_added: bool,
    pub(crate) service_database_list_added: bool,
    pub(crate) feature_added: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cargo_feature_baseline: Option<CargoFeatureBaseline>,
    pub(crate) provider_registration_added: bool,
    pub(crate) database_import_added: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum RecoveryAction {
    DatabaseAdd(DatabaseAddRecovery),
    Module(ModuleRecovery),
}

impl From<DatabaseAddRecovery> for RecoveryAction {
    fn from(action: DatabaseAddRecovery) -> Self {
        Self::DatabaseAdd(action)
    }
}

impl From<ModuleRecovery> for RecoveryAction {
    fn from(action: ModuleRecovery) -> Self {
        Self::Module(action)
    }
}

pub(super) trait IntoJournalChange {
    fn into_change(self) -> (String, PathBuf, Option<String>, Option<String>);
}

impl IntoJournalChange for (String, PathBuf, String, String) {
    fn into_change(self) -> (String, PathBuf, Option<String>, Option<String>) {
        (self.0, self.1, Some(self.2), Some(self.3))
    }
}

impl IntoJournalChange for (String, PathBuf, Option<String>, Option<String>) {
    fn into_change(self) -> (String, PathBuf, Option<String>, Option<String>) {
        self
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(crate) enum ModuleRecovery {
    DatabaseProviderRemove {
        provider: String,
        facade_dependency: String,
        ownership_baseline: CargoFeatureBaseline,
        registration_added: bool,
        import_added: bool,
        owned_features: Vec<String>,
        required_features: Vec<String>,
        ownership_order: Option<Vec<String>>,
    },
    AuthenticationAdd {
        owned_features: Vec<String>,
    },
    AuthenticationRemove {
        owned_features: Option<Vec<String>>,
        required_features: Option<Vec<String>>,
        ownership_order: Option<Vec<String>>,
    },
    ObservabilityAdd {
        facade_dependency: String,
        owned_features: Vec<String>,
    },
    ObservabilityRemove {
        facade_dependency: String,
        owned_features: Option<Vec<String>>,
        required_features: Option<Vec<String>>,
        ownership_order: Option<Vec<String>>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct JournalChange {
    resource_id: String,
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum JournalPhase {
    Applying,
    Committed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct RecoveryJournal {
    version: u8,
    phase: JournalPhase,
    action: RecoveryAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git_state: Option<GitSnapshotState>,
    changes: Vec<JournalChange>,
    integrity: String,
}

pub(super) fn begin(
    root: &Path,
    action: &RecoveryAction,
    changes: impl Iterator<Item = impl IntoJournalChange>,
) -> Result<PathBuf, String> {
    let path = journal_path(root);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            return Err(
                "an interrupted composition transaction exists; run `axvora recover` first"
                    .to_owned(),
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    let key = load_or_create_key(root)?;
    let mut journal_changes = Vec::new();
    for item in changes {
        let (resource_id, file_path, before, after) = item.into_change();
        let parent = file_path
            .parent()
            .ok_or("composition resource has no parent")?
            .canonicalize()
            .map_err(|error| format!("{}: {error}", file_path.display()))?;
        let name = file_path
            .file_name()
            .ok_or("composition resource has no file name")?;
        let relative = parent
            .strip_prefix(root)
            .map_err(|_| {
                format!(
                    "composition resource is outside the application root: {}",
                    file_path.display()
                )
            })?
            .join(name);
        journal_changes.push(JournalChange {
            resource_id,
            path: relative,
            before: before
                .map(|contents| digest(&key, contents.as_bytes()))
                .transpose()?,
            after: after
                .map(|contents| digest(&key, contents.as_bytes()))
                .transpose()?,
        });
    }
    let journal = RecoveryJournal {
        version: JOURNAL_VERSION,
        phase: JournalPhase::Applying,
        action: action.clone(),
        git_state: Some(match GitSnapshot::capture(root)? {
            Some(snapshot) => GitSnapshotState::Repository(snapshot),
            None => GitSnapshotState::NotRepository,
        }),
        changes: journal_changes,
        integrity: String::new(),
    };
    write_journal(&path, &journal, &key)?;
    Ok(path)
}

pub(super) fn mark_committed(path: &Path) -> Result<(), String> {
    let key = load_existing_key(
        path.parent()
            .and_then(Path::parent)
            .ok_or("composition journal has no project root")?,
    )?;
    let mut journal = read_journal(path, &key)?;
    journal.phase = JournalPhase::Committed;
    write_journal(path, &journal, &key)
}

pub(super) fn clear(path: &Path) -> Result<(), String> {
    remove_if_present(path)?;
    remove_if_present(&key_path(path))
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

pub(crate) fn recover(root: &Path) -> Result<String, String> {
    let path = journal_path(root);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(format!(
                "refusing unsafe composition journal path: {}",
                path.display()
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok("No interrupted composition transaction was found.".to_owned());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }
    let _lock = ProjectLock::acquire(root)?;
    let key = load_existing_key(root)?;
    let journal = match read_journal(&path, &key) {
        Ok(journal) => journal,
        Err(error) if error.starts_with("missing journal:") => {
            return Ok("No interrupted composition transaction was found.".to_owned());
        }
        Err(error) => return Err(error),
    };
    if journal.version != 1 && journal.version != JOURNAL_VERSION {
        return Err(format!(
            "unsupported composition journal version {}; preserve `{}` and contact the project maintainer",
            journal.version,
            path.display()
        ));
    }
    if journal.phase == JournalPhase::Committed {
        clear(&path)?;
        return Ok(
            "The composition transaction was committed; its journal was cleared.".to_owned(),
        );
    }
    if let Some(expected) = &journal.git_state {
        let current = GitSnapshot::capture(root)?;
        let matches = match (expected, current) {
            (GitSnapshotState::NotRepository, None) => true,
            (GitSnapshotState::Repository(expected), Some(current)) => {
                expected.same_git_state(&current)
            }
            _ => false,
        };
        if !matches {
            return Err(
                "repository branch or HEAD changed since the interrupted transaction; inspect the project or restore its Git state before retrying recovery; journal preserved"
                    .to_owned(),
            );
        }
    }

    let mut rollback = Vec::new();
    let mut conflicts = Vec::new();
    for change in &journal.changes {
        let target = paths::checked_path(root, &change.path)?;
        let contents = paths::read_optional(&target)?;
        let current = contents
            .as_deref()
            .map(|bytes| digest(&key, bytes))
            .transpose()?;
        if current == change.before {
            continue;
        }
        if current != change.after {
            conflicts.push(change.resource_id.clone());
            continue;
        }
        let source = contents
            .map(String::from_utf8)
            .transpose()
            .map_err(|_| format!("{} is not valid UTF-8; recovery refused", target.display()))?;
        let restored = undo::resource(&change.resource_id, source, &journal.action)?;
        let restored_digest = restored
            .as_deref()
            .map(|contents| digest(&key, contents.as_bytes()))
            .transpose()?;
        if restored_digest != change.before {
            return Err(format!(
                "recovery could not reconstruct the recorded pre-transaction state for `{}`; file was left untouched",
                change.resource_id
            ));
        }
        rollback.push((change, target, restored));
    }
    if !conflicts.is_empty() {
        return Err(format!(
            "composition recovery found modified resources: {}; no files were changed",
            conflicts.join(", ")
        ));
    }
    for (change, target, restored) in rollback {
        let current = paths::read_optional(&target)?;
        let current_digest = current
            .as_deref()
            .map(|contents| digest(&key, contents))
            .transpose()?;
        if current_digest != change.after {
            return Err(format!(
                "{} changed during recovery; journal retained and unexpected contents preserved",
                target.display()
            ));
        }
        match restored {
            Some(contents) => match current.as_deref() {
                Some(current) => {
                    let current = std::str::from_utf8(current).map_err(|_| {
                        format!("{} is not valid UTF-8; recovery refused", target.display())
                    })?;
                    atomic_write_if_unchanged(&target, current, &contents)
                        .map_err(|error| format!("{}: {error}", target.display()))?;
                }
                None => write_new_file(&target, &contents)?,
            },
            None => {
                let current = current
                    .as_deref()
                    .ok_or_else(|| format!("{} disappeared during recovery", target.display()))?;
                let current = std::str::from_utf8(current).map_err(|_| {
                    format!("{} is not valid UTF-8; recovery refused", target.display())
                })?;
                remove_file_if_unchanged(&target, current)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
            }
        }
        #[cfg(test)]
        if std::env::var_os("AXVORA_TEST_EXIT_AFTER_RECOVERY_WRITE").is_some() {
            // A subprocess-only failpoint verifies that another recovery pass
            // can resume after the process stops between resource restores.
            std::process::exit(87);
        }
    }
    for change in &journal.changes {
        let target = paths::checked_path(root, &change.path)?;
        let contents = paths::read_optional(&target)?;
        let current = contents
            .as_deref()
            .map(|bytes| digest(&key, bytes))
            .transpose()?;
        if current != change.before {
            return Err(format!(
                "recovery verification failed for `{}`; journal retained",
                change.resource_id
            ));
        }
    }
    clear(&path)?;
    Ok("Interrupted composition was safely rolled back.".to_owned())
}

#[cfg(test)]
mod tests;
