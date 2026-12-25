//! Public facade for building AXVORA applications.
//!
//! The facade re-exports the host, the service contracts, and every optional
//! capability behind a matching Cargo feature. Enable only what an application
//! needs; disabled capabilities add no dependency and no code.
//!
//! `ai-memory-privacy` exposes purpose-bound `ai::memory::ClassifiedMemory`
//! together with the collection policies in `audit::privacy` and tenant IDs
//! in `tenancy`. Compose with `ai-memory-sqlite` or `ai-memory-postgres` for
//! persistence. These controls apply to callers using `ClassifiedMemory`.

pub use axum;
pub use axvora_core::{
    RouteContract, Service, ServiceContext, ServiceDatabaseDependency, ServiceDependency,
    ServiceDescriptor, ServiceId,
};
pub use axvora_db as database;
#[cfg(feature = "openapi")]
pub use axvora_host::OpenApiDocument;
pub use axvora_host::{
    ApplicationConfig, Axvora, AxvoraBuilder, ConfigurationError, HostError, HttpService,
    RunningAxvora, ServiceEndpointSettings, ServiceSettings,
};

#[cfg(feature = "ai")]
pub use axvora_ai as ai;
#[cfg(feature = "api")]
pub use axvora_api as api;
#[cfg(feature = "audit")]
pub use axvora_audit as audit;
#[cfg(feature = "auth")]
pub use axvora_auth as auth;
#[cfg(all(feature = "auth", feature = "auth-oidc-http"))]
pub use axvora_auth::OidcHttpClient;
#[cfg(feature = "authz")]
pub use axvora_authz as authz;
#[cfg(feature = "calendar")]
pub use axvora_calendar as calendar;
#[cfg(feature = "service-communication")]
pub use axvora_communication as communication;
#[cfg(feature = "crypto")]
pub use axvora_crypto as crypto;
#[cfg(feature = "documents")]
pub use axvora_documents as documents;
#[cfg(feature = "flags")]
pub use axvora_flags as flags;
#[cfg(feature = "security")]
pub use axvora_host::security;
#[cfg(feature = "session")]
pub use axvora_host::{
    CurrentSession, Session, SessionConfig, SessionManager, SessionSameSite, require_session,
    session_middleware, with_cookie,
};
#[cfg(feature = "i18n")]
pub use axvora_i18n as i18n;
#[cfg(feature = "integration")]
pub use axvora_integration as integration;
#[cfg(feature = "jobs")]
pub use axvora_jobs as jobs;
#[cfg(feature = "messaging")]
pub use axvora_messaging as messaging;
#[cfg(feature = "notifications")]
pub use axvora_notifications as notifications;
#[cfg(feature = "observability")]
pub use axvora_observability as observability;
#[cfg(feature = "query")]
pub use axvora_query as query;
#[cfg(feature = "resilience")]
pub use axvora_resilience as resilience;
#[cfg(feature = "storage")]
pub use axvora_storage as storage;
#[cfg(feature = "tenancy")]
pub use axvora_tenancy as tenancy;
#[cfg(feature = "transfer")]
pub use axvora_transfer as transfer;
#[cfg(feature = "workflow")]
pub use axvora_workflow as workflow;

/// Result type returned by AXVORA host operations.
pub type Result<T> = std::result::Result<T, HostError>;

/// Starts a builder for a composed application.
///
/// ```
/// let application = axvora::builder()
///     .application_name("example")
///     .build()?;
/// let _router = application.into_router();
/// # Ok::<(), axvora::HostError>(())
/// ```
pub fn builder() -> AxvoraBuilder {
    AxvoraBuilder::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_composes_an_application_without_services() -> std::result::Result<(), HostError> {
        let application = builder().application_name("facade-test").build()?;
        let _router = application.into_router();
        Ok(())
    }

    #[test]
    fn database_alias_exposes_contracts() -> std::result::Result<(), database::DatabaseError> {
        let id = database::DatabaseId::new("orders")?;
        assert_eq!(id.as_str(), "orders");
        Ok(())
    }

    #[cfg(feature = "workflow")]
    #[test]
    fn workflow_builder_is_reexported() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let definition = workflow::WorkflowDefinition::builder("order", "draft")
            .transition(workflow::Transition::new("submit", "draft", "submitted"))
            .build()?;
        assert_eq!(definition.states().count(), 2);
        Ok(())
    }

    #[cfg(feature = "full")]
    #[test]
    fn full_feature_reexports_every_capability_module() {
        #[allow(unused_imports)]
        use crate::{
            ai, api, audit, auth, authz, calendar, communication, crypto, documents, flags, i18n,
            integration, jobs, messaging, notifications, observability, query, resilience, storage,
            tenancy, transfer, workflow,
        };
    }
}
