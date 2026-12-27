use std::fs;

use super::super::{path::ensure_managed_regular_file, recovery, transaction::ProjectLock};
use super::ensure_missing_file;
use super::{CompositionPlan, PlannedFileChange, PlannedFileDelete};
use crate::file_ops::{atomic_write_if_unchanged, remove_file_if_unchanged, write_new_file};

impl CompositionPlan {
    /// Applies changes using atomic per-file replacement. Multi-file changes
    /// with a recovery action persist a content-free journal for conflict-aware
    /// restart recovery.
    pub(crate) fn apply(&self) -> Result<(), String> {
        let root = &self.scope.application().root;
        let _lock = ProjectLock::acquire(root)?;
        self.revalidate()?;
        let changed_files = self
            .changes
            .iter()
            .filter(|change| change.expected != change.replacement)
            .count()
            + self.creates.len()
            + self.deletes.len();
        let journal = self
            .recovery
            .as_ref()
            .filter(|_| changed_files > 1)
            .map(|action| {
                recovery::begin(
                    root,
                    action,
                    self.changes
                        .iter()
                        .filter(|change| change.expected != change.replacement)
                        .map(|change| {
                            (
                                change.resource.resource_id.clone(),
                                change.path.clone(),
                                Some(change.expected.clone()),
                                Some(change.replacement.clone()),
                            )
                        })
                        .chain(self.creates.iter().map(|create| {
                            (
                                create.resource.resource_id.clone(),
                                create.path.clone(),
                                None,
                                Some(create.contents.clone()),
                            )
                        }))
                        .chain(self.deletes.iter().map(|delete| {
                            (
                                delete.resource.resource_id.clone(),
                                delete.path.clone(),
                                Some(delete.expected.clone()),
                                None,
                            )
                        })),
                )
            })
            .transpose()?;
        for (index, change) in self.changes.iter().enumerate() {
            if change.expected == change.replacement {
                continue;
            }
            if let Err(error) = self.revalidate_git_snapshot() {
                return Err(self.git_conflict(error, journal.as_deref()));
            }
            if let Err(error) = self.revalidate_change(change) {
                return Err(self.finish_failed_apply(index, 0, 0, error, journal.as_deref()));
            }
            if let Err(error) =
                atomic_write_if_unchanged(&change.path, &change.expected, &change.replacement)
            {
                return Err(self.finish_failed_apply(
                    index + 1,
                    0,
                    0,
                    error.to_string(),
                    journal.as_deref(),
                ));
            }
            #[cfg(test)]
            if std::env::var_os("AXVORA_TEST_EXIT_AFTER_COMPOSITION_WRITE").is_some() {
                // A subprocess-only failpoint verifies the persisted journal
                // after process exit without running rollback destructors.
                std::process::exit(86);
            }
        }
        for (index, create) in self.creates.iter().enumerate() {
            if let Err(error) = self.revalidate_git_snapshot() {
                return Err(self.git_conflict(error, journal.as_deref()));
            }
            if let Err(error) = ensure_missing_file(&create.path) {
                return Err(self.finish_failed_apply(
                    self.changes.len(),
                    index,
                    0,
                    format!(
                        "stale composition plan for module `{}` at resource `{}`: {error}",
                        self.module_id, create.resource.resource_id
                    ),
                    journal.as_deref(),
                ));
            }
            if let Err(error) = write_new_file(&create.path, &create.contents) {
                return Err(self.finish_failed_apply(
                    self.changes.len(),
                    // The create may have left a partial file if its write or
                    // cleanup failed. Include it in rollback inspection so the
                    // journal cannot be cleared while an unknown file remains.
                    index + 1,
                    0,
                    error,
                    journal.as_deref(),
                ));
            }
        }
        for (index, delete) in self.deletes.iter().enumerate() {
            if let Err(error) = self.revalidate_git_snapshot() {
                return Err(self.git_conflict(error, journal.as_deref()));
            }
            if let Err(error) = self.revalidate_delete(delete) {
                return Err(self.finish_failed_apply(
                    self.changes.len(),
                    self.creates.len(),
                    index,
                    error,
                    journal.as_deref(),
                ));
            }
            if let Err(error) = remove_file_if_unchanged(&delete.path, &delete.expected) {
                return Err(self.finish_failed_apply(
                    self.changes.len(),
                    self.creates.len(),
                    index,
                    format!("{}: {error}", delete.path.display()),
                    journal.as_deref(),
                ));
            }
        }
        if let Err(error) = self.revalidate_git_snapshot() {
            return Err(self.git_conflict(error, journal.as_deref()));
        }
        if let Err(error) = self.verify() {
            return Err(self.finish_failed_apply(
                self.changes.len(),
                self.creates.len(),
                self.deletes.len(),
                error,
                journal.as_deref(),
            ));
        }
        if let Err(error) = self.revalidate_git_snapshot() {
            return Err(self.git_conflict(error, journal.as_deref()));
        }
        if let Some(journal) = &journal {
            if let Err(error) = recovery::mark_committed(journal) {
                return Err(self.finish_failed_apply(
                    self.changes.len(),
                    self.creates.len(),
                    self.deletes.len(),
                    error,
                    Some(journal),
                ));
            }
            recovery::clear(journal).map_err(|error| {
                format!("composition was committed, but its journal could not be cleared: {error}; run `axvora recover`")
            })?;
        }
        Ok(())
    }

    fn revalidate_change(&self, change: &PlannedFileChange) -> Result<(), String> {
        ensure_managed_regular_file(&change.path)?;
        let current = fs::read_to_string(&change.path)
            .map_err(|error| format!("{}: {error}", change.path.display()))?;
        if current != change.expected {
            return Err(format!(
                "stale composition plan for module `{}` at resource `{}`: {} changed during apply; recovery preserved it",
                self.module_id,
                change.resource.resource_id,
                change.path.display()
            ));
        }
        Ok(())
    }

    fn git_conflict(&self, cause: String, journal: Option<&std::path::Path>) -> String {
        match journal {
            Some(journal) => format!(
                "{cause}; automatic rollback was withheld to preserve Git changes; journal retained at {}; restore the original branch/HEAD before running `axvora recover`, or inspect the affected resources manually",
                journal.display()
            ),
            None => format!(
                "{cause}; automatic rollback was withheld to preserve Git changes; inspect the affected resource before planning again"
            ),
        }
    }

    pub(super) fn revalidate_delete(&self, delete: &PlannedFileDelete) -> Result<(), String> {
        ensure_managed_regular_file(&delete.path)?;
        let current = fs::read_to_string(&delete.path)
            .map_err(|error| format!("{}: {error}", delete.path.display()))?;
        if current != delete.expected {
            return Err(format!(
                "stale composition plan for module `{}` at resource `{}`: {} changed before deletion; unexpected contents preserved",
                self.module_id,
                delete.resource.resource_id,
                delete.path.display()
            ));
        }
        Ok(())
    }

    pub(super) fn finish_failed_apply(
        &self,
        applied_changes: usize,
        applied_creates: usize,
        applied_deletes: usize,
        cause: String,
        journal: Option<&std::path::Path>,
    ) -> String {
        let (error, rolled_back) =
            self.rollback_after_failure(applied_changes, applied_creates, applied_deletes, cause);
        if rolled_back
            && let Some(journal) = journal
            && let Err(clear_error) = recovery::clear(journal)
        {
            return format!(
                "{error}; rollback succeeded but journal cleanup failed: {clear_error}"
            );
        }
        error
    }
}
