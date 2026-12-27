use std::{fs, path::Path};

use super::super::path::ensure_managed_regular_file;
use super::CompositionPlan;
use crate::file_ops::{atomic_write_if_unchanged, remove_file_if_unchanged, write_new_file};

impl CompositionPlan {
    /// Restores only files that still contain this plan's exact replacement.
    /// A concurrent editor change is reported and left untouched.
    pub(super) fn rollback_after_failure(
        &self,
        applied_changes: usize,
        applied_creates: usize,
        applied_deletes: usize,
        cause: String,
    ) -> (String, bool) {
        let mut rollback_failures = Vec::new();
        for created in self.creates[..applied_creates.min(self.creates.len())]
            .iter()
            .rev()
        {
            let current = match read_optional_managed_file(&created.path) {
                Ok(Some(current)) => current,
                Ok(None) => continue,
                Err(error) => {
                    rollback_failures.push(format!("{}: {error}", created.path.display()));
                    continue;
                }
            };
            if current != created.contents {
                rollback_failures.push(format!(
                    "{} changed after creation; preserved the unexpected contents",
                    created.path.display()
                ));
                continue;
            }
            if let Err(error) = remove_file_if_unchanged(&created.path, &created.contents)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                rollback_failures.push(format!("{}: {error}", created.path.display()));
            }
        }
        for deleted in self.deletes[..applied_deletes.min(self.deletes.len())]
            .iter()
            .rev()
        {
            match read_optional_managed_file(&deleted.path) {
                Ok(Some(current)) if current == deleted.expected => continue,
                Ok(Some(_)) => {
                    rollback_failures.push(format!(
                        "{} changed after deletion; preserved the unexpected contents",
                        deleted.path.display()
                    ));
                    continue;
                }
                Ok(None) => {}
                Err(error) => {
                    rollback_failures.push(format!("{}: {error}", deleted.path.display()));
                    continue;
                }
            }
            if let Err(error) = write_new_file(&deleted.path, &deleted.expected) {
                rollback_failures.push(error);
            }
        }
        for applied in self.changes[..applied_changes.min(self.changes.len())]
            .iter()
            .rev()
        {
            if applied.expected == applied.replacement {
                continue;
            }
            let current = match read_optional_managed_file(&applied.path) {
                Ok(Some(current)) => current,
                Ok(None) => {
                    rollback_failures.push(format!(
                        "{} disappeared during rollback",
                        applied.path.display()
                    ));
                    continue;
                }
                Err(error) => {
                    rollback_failures.push(format!("{}: {error}", applied.path.display()));
                    continue;
                }
            };
            if current == applied.expected {
                continue;
            }
            if current != applied.replacement {
                rollback_failures.push(format!(
                    "{} changed after apply; preserved the unexpected contents",
                    applied.path.display()
                ));
                continue;
            }
            if let Err(error) =
                atomic_write_if_unchanged(&applied.path, &current, &applied.expected)
            {
                rollback_failures.push(format!("{}: {error}", applied.path.display()));
            }
        }
        if rollback_failures.is_empty() {
            (cause, true)
        } else {
            (
                format!(
                    "{cause}; rollback needs recovery for {}",
                    rollback_failures.join(", ")
                ),
                false,
            )
        }
    }
}

fn read_optional_managed_file(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            ensure_managed_regular_file(path)?;
            fs::read_to_string(path)
                .map(Some)
                .map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
