//! Additive project configuration commands.

mod auth;
mod database;
mod feature_ownership;
mod manifest;
mod observability;

#[cfg(test)]
mod tests;

use crate::{
    cli::AddCommand,
    output::{Signal, human_status},
};

pub(crate) use auth::undo_auth_add;
pub(crate) use auth::undo_auth_remove;
pub(super) use auth::{AuthOptions, add_auth};
pub(crate) use database::ProviderRemovalUndo;
pub(crate) use database::undo_database_provider;
pub(crate) use database::undo_database_provider_remove;
#[cfg(test)]
pub(super) use database::wire_database_provider;
pub(super) use database::{
    add_database, add_database_with_adoption, plan_database, plan_database_with_adoption,
    remove_database, remove_database_provider,
};
#[cfg(test)]
#[cfg(test)]
pub(crate) use manifest::enable_dependency_feature;
pub(crate) use manifest::{disable_dependency_feature, restore_dependency_shape};
pub(super) use observability::add_observability;
pub(crate) use observability::{undo_observability_add, undo_observability_remove};

pub(super) fn execute(command: AddCommand) -> Result<(), String> {
    match command {
        AddCommand::Auth {
            jwt,
            oidc,
            session,
            csrf,
            remove,
            allow_public_routes,
            file,
            manifest,
        } => {
            let message = add_auth(
                &file,
                &manifest,
                &AuthOptions {
                    jwt,
                    oidc,
                    session,
                    csrf,
                    remove,
                    allow_public_routes,
                },
            )?;
            human_status(Signal::Success, &message);
            Ok(())
        }
        AddCommand::Database {
            name,
            provider,
            url,
            service,
            adopt_existing,
            dry_run,
            file,
            manifest,
        } => {
            let message = if dry_run {
                if adopt_existing {
                    plan_database_with_adoption(
                        &file,
                        &manifest,
                        &name,
                        provider.as_deref(),
                        url.as_deref(),
                        service.as_deref(),
                        true,
                    )?
                } else {
                    plan_database(
                        &file,
                        &manifest,
                        &name,
                        provider.as_deref(),
                        url.as_deref(),
                        service.as_deref(),
                    )?
                }
            } else {
                if adopt_existing {
                    add_database_with_adoption(
                        &file,
                        &manifest,
                        &name,
                        provider.as_deref(),
                        url.as_deref(),
                        service.as_deref(),
                        true,
                    )?
                } else {
                    add_database(
                        &file,
                        &manifest,
                        &name,
                        provider.as_deref(),
                        url.as_deref(),
                        service.as_deref(),
                    )?
                }
            };
            human_status(
                if dry_run {
                    Signal::Info
                } else {
                    Signal::Success
                },
                &message,
            );
            Ok(())
        }
        AddCommand::Observability { remove, manifest } => {
            let message = add_observability(&manifest, remove)?;
            human_status(
                if remove {
                    Signal::Info
                } else {
                    Signal::Success
                },
                &message,
            );
            Ok(())
        }
    }
}
