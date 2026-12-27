/// The built-in database integration owned by the CLI composition engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DatabaseModule {
    pub(crate) id: &'static str,
    pub(crate) migration_feature: &'static str,
    pub(crate) provider_module: &'static str,
    pub(crate) provider_type: &'static str,
}

/// Internal metadata for the supported deny-by-default authentication module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AuthenticationModule {
    pub(crate) id: &'static str,
    pub(crate) facade_feature: &'static str,
    pub(crate) managed_features: [&'static str; 5],
    pub(crate) security_resource: &'static str,
    pub(crate) module_marker: &'static str,
    pub(crate) security_wiring_marker: &'static str,
}

/// Internal metadata for the optional structured logging integration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObservabilityModule {
    pub(crate) id: &'static str,
    pub(crate) facade_feature: &'static str,
    pub(crate) logging_feature: &'static str,
    pub(crate) module_marker: &'static str,
    pub(crate) wiring_marker: &'static str,
}

const OBSERVABILITY_MODULE: ObservabilityModule = ObservabilityModule {
    id: "observability.logging",
    facade_feature: "observability",
    logging_feature: "observability-logging",
    module_marker: "    // axvora:observability",
    wiring_marker: "axvora:observability-logging",
};

pub(crate) fn observability_module() -> &'static ObservabilityModule {
    &OBSERVABILITY_MODULE
}

const AUTHENTICATION_MODULE: AuthenticationModule = AuthenticationModule {
    id: "authentication.api-key",
    facade_feature: "security",
    managed_features: ["security", "auth-jwt", "auth-oidc-http", "session", "csrf"],
    security_resource: "src/security.rs",
    module_marker: "mod security; // axvora:auth",
    security_wiring_marker: "    let builder = builder.security(security::layer()?); // axvora:auth-security",
};

pub(crate) fn authentication_module() -> &'static AuthenticationModule {
    &AUTHENTICATION_MODULE
}

const DATABASE_MODULES: [DatabaseModule; 3] = [
    DatabaseModule {
        id: "sqlite",
        migration_feature: "sqlite-migrations",
        provider_module: "sqlite",
        provider_type: "SqliteProvider",
    },
    DatabaseModule {
        id: "postgres",
        migration_feature: "postgres-migrations",
        provider_module: "postgres",
        provider_type: "PostgresProvider",
    },
    DatabaseModule {
        id: "mysql",
        migration_feature: "mysql-migrations",
        provider_module: "mysql",
        provider_type: "MySqlProvider",
    },
];

pub(crate) fn database_module(id: &str) -> Option<&'static DatabaseModule> {
    DATABASE_MODULES.iter().find(|module| module.id == id)
}

pub(crate) fn supported_database_providers() -> String {
    DATABASE_MODULES
        .iter()
        .map(|module| module.id)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn database_modules() -> impl Iterator<Item = &'static DatabaseModule> {
    DATABASE_MODULES.iter()
}
