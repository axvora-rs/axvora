use std::{collections::BTreeSet, fs, path::PathBuf};

mod apply;
mod rollback;

use super::{
    git_snapshot::GitSnapshot,
    path::ensure_managed_regular_file,
    recovery::RecoveryAction,
    scope::{CompositionScope, ManagedResourceScope},
};

/// A prepared set of source changes for one application composition operation.
///
/// The plan is process-local. It intentionally has no `Debug` implementation:
/// configuration files may contain developer-owned sensitive values.
pub(crate) struct CompositionPlan {
    pub(crate) module_id: String,
    pub(crate) scope: CompositionScope,
    pub(crate) package_manifest: Option<PathBuf>,
    pub(crate) git_snapshot: Option<GitSnapshot>,
    pub(crate) changes: Vec<PlannedFileChange>,
    pub(crate) creates: Vec<PlannedFileCreate>,
    pub(crate) deletes: Vec<PlannedFileDelete>,
    pub(crate) recovery: Option<RecoveryAction>,
}

pub(crate) struct PlannedFileChange {
    pub(super) resource: ManagedResourceScope,
    pub(super) path: PathBuf,
    pub(super) expected: String,
    pub(super) replacement: String,
}

pub(crate) struct PlannedFileCreate {
    pub(super) resource: ManagedResourceScope,
    pub(super) path: PathBuf,
    pub(super) contents: String,
}

impl PlannedFileCreate {
    pub(crate) fn new(resource: ManagedResourceScope, path: PathBuf, contents: String) -> Self {
        Self {
            resource,
            path,
            contents,
        }
    }
}

pub(crate) struct PlannedFileDelete {
    pub(super) resource: ManagedResourceScope,
    pub(super) path: PathBuf,
    pub(super) expected: String,
}

impl PlannedFileDelete {
    pub(crate) fn new(resource: ManagedResourceScope, path: PathBuf, expected: String) -> Self {
        Self {
            resource,
            path,
            expected,
        }
    }
}

impl PlannedFileChange {
    pub(crate) fn new(
        resource: ManagedResourceScope,
        path: PathBuf,
        expected: String,
        replacement: String,
    ) -> Self {
        Self {
            resource,
            path,
            expected,
            replacement,
        }
    }
}

impl CompositionPlan {
    /// Returns a content-free summary suitable for CLI planning output.
    pub(crate) fn summary(&self) -> String {
        let resources = self
            .changes
            .iter()
            .map(|change| format!("`{}`", change.resource.resource_id))
            .chain(
                self.creates
                    .iter()
                    .map(|create| format!("`{}`", create.resource.resource_id)),
            )
            .chain(
                self.deletes
                    .iter()
                    .map(|delete| format!("`{}`", delete.resource.resource_id)),
            )
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "Composition plan `{}` updates: {resources}.",
            self.module_id
        )
    }

    /// Rechecks the complete input snapshot before the first write.
    pub(crate) fn revalidate(&self) -> Result<(), String> {
        self.revalidate_git_snapshot()?;
        let mut resources = BTreeSet::new();
        for path in self
            .changes
            .iter()
            .map(|change| &change.path)
            .chain(self.creates.iter().map(|create| &create.path))
            .chain(self.deletes.iter().map(|delete| &delete.path))
        {
            if !resources.insert(path) {
                return Err(format!(
                    "invalid composition plan for module `{}`: resource path is listed more than once: {}",
                    self.module_id,
                    path.display()
                ));
            }
        }
        if self.package_manifest.as_ref().is_some_and(|manifest| {
            !self.changes.iter().any(|change| &change.path == manifest)
                && !self.deletes.iter().any(|delete| &delete.path == manifest)
        }) {
            return Err(format!(
                "invalid composition plan for module `{}`: package manifest is not part of the change snapshot",
                self.module_id,
            ));
        }
        for change in &self.changes {
            ensure_managed_regular_file(&change.path)?;
            let current = fs::read_to_string(&change.path)
                .map_err(|error| format!("{}: {error}", change.path.display()))?;
            if current != change.expected {
                return Err(format!(
                    "stale composition plan for module `{}` at resource `{}`: {} changed after planning; inspect and plan again",
                    self.module_id,
                    change.resource.resource_id,
                    change.path.display()
                ));
            }
        }
        for create in &self.creates {
            ensure_missing_file(&create.path).map_err(|error| {
                format!(
                    "stale composition plan for module `{}` at resource `{}`: {error}",
                    self.module_id, create.resource.resource_id
                )
            })?;
        }
        for delete in &self.deletes {
            self.revalidate_delete(delete)?;
        }
        Ok(())
    }

    pub(super) fn revalidate_git_snapshot(&self) -> Result<(), String> {
        let current_git_snapshot = GitSnapshot::capture(&self.scope.application().root)?;
        if current_git_snapshot != self.git_snapshot {
            return Err(format!(
                "stale composition plan for module `{}`: Git branch or HEAD changed after planning; inspect and plan again",
                self.module_id
            ));
        }
        Ok(())
    }

    /// Confirms every managed resource matches its planned final state.
    pub(crate) fn verify(&self) -> Result<(), String> {
        for change in &self.changes {
            ensure_managed_regular_file(&change.path)?;
            let current = fs::read_to_string(&change.path)
                .map_err(|error| format!("{}: {error}", change.path.display()))?;
            if current != change.replacement {
                return Err(format!(
                    "composition verification failed for module `{}` at resource `{}`: {} differs from the planned result",
                    self.module_id,
                    change.resource.resource_id,
                    change.path.display()
                ));
            }
        }
        for create in &self.creates {
            ensure_managed_regular_file(&create.path)?;
            let current = fs::read_to_string(&create.path)
                .map_err(|error| format!("{}: {error}", create.path.display()))?;
            if current != create.contents {
                return Err(format!(
                    "composition verification failed for module `{}` at resource `{}`: {} differs from the planned result",
                    self.module_id,
                    create.resource.resource_id,
                    create.path.display()
                ));
            }
        }
        for delete in &self.deletes {
            match fs::symlink_metadata(&delete.path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", delete.path.display())),
                Ok(_) => {
                    return Err(format!(
                        "composition verification failed for module `{}` at resource `{}`: {} still exists",
                        self.module_id,
                        delete.resource.resource_id,
                        delete.path.display()
                    ));
                }
            }
        }
        Ok(())
    }
}

fn ensure_missing_file(path: &std::path::Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
        Ok(_) => Err(format!(
            "refusing to overwrite existing resource: {}",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests;
