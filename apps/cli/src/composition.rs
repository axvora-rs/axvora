//! Internal application composition contracts.

mod compatibility;
mod definitions;
mod git_snapshot;
pub(crate) use git_snapshot::GitSnapshot;
mod inspect;
mod ownership;
pub(crate) use ownership::{
    ResourceDrift, ResourceProvenance, ResourceSharing, clear_marker,
    clear_owned_service_reference, inspect_marker, mark_adopted, mark_managed,
    owned_service_references, record_owned_service_reference, require_removable,
};
mod path;
mod plan;
mod recovery;
mod scope;
#[cfg(test)]
mod test_support;
mod transaction;

pub(super) use compatibility::resolve_database_provider;
pub(super) use definitions::{
    authentication_module, database_module, database_modules, observability_module,
};
pub(super) use inspect::{CompositionContract, ProjectInspection};
pub(super) use plan::{CompositionPlan, PlannedFileChange, PlannedFileCreate, PlannedFileDelete};
pub(super) use recovery::{
    CargoFeatureBaseline, DatabaseAddRecovery, ModuleRecovery, RecoveryAction, recover,
};
pub(super) use scope::{
    ApplicationScope, CompositionScope, ManagedResourceScope, ProviderInstanceScope, ProviderScope,
    ServiceScope,
};
