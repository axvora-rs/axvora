use std::path::PathBuf;

/// A Cargo package is distinct from its optional containing workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CargoPackageScope {
    pub(crate) manifest: PathBuf,
    pub(crate) name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CargoWorkspaceScope {
    pub(crate) manifest: PathBuf,
}

/// One application composition root inside a Cargo package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ApplicationScope {
    pub(crate) root: PathBuf,
    pub(crate) package: CargoPackageScope,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ServiceScope {
    pub(crate) application: ApplicationScope,
    pub(crate) service_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProviderScope {
    pub(crate) application: ApplicationScope,
    pub(crate) provider_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProviderInstanceScope {
    pub(crate) provider: ProviderScope,
    pub(crate) instance_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CompositionScope {
    Application(ApplicationScope),
    ProviderInstance(ProviderInstanceScope),
}

impl CompositionScope {
    pub(crate) fn application(&self) -> &ApplicationScope {
        match self {
            Self::Application(application) => application,
            Self::ProviderInstance(instance) => &instance.provider.application,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManagedResourceScope {
    pub(crate) application: ApplicationScope,
    pub(crate) resource_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_and_instance_scopes_keep_distinct_identity() {
        let application = ApplicationScope {
            root: PathBuf::from("app"),
            package: CargoPackageScope {
                manifest: PathBuf::from("app/Cargo.toml"),
                name: "app".to_owned(),
            },
        };
        let provider = ProviderScope {
            application,
            provider_id: "postgres".to_owned(),
        };
        let first = ProviderInstanceScope {
            provider: provider.clone(),
            instance_id: "primary".to_owned(),
        };
        let second = ProviderInstanceScope {
            provider,
            instance_id: "analytics".to_owned(),
        };

        assert_ne!(first, second);
        assert_eq!(first.instance_id, "primary");
    }
}
