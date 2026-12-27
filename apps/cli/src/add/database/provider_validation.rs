use std::{fs, path::Path, str::FromStr};

use axvora_db::DatabaseId;
use toml_edit::{DocumentMut, Item};

pub(super) fn ensure_provider_has_no_instances(
    config_path: &Path,
    provider: &str,
) -> Result<(), String> {
    let source = fs::read_to_string(config_path)
        .map_err(|error| format!("{}: {error}", config_path.display()))?;
    let config = DocumentMut::from_str(&source)
        .map_err(|error| format!("{}: invalid TOML: {error}", config_path.display()))?;
    let Some(databases) = config.get("databases") else {
        return Ok(());
    };
    let databases = databases
        .as_table()
        .ok_or_else(|| "[databases] must be a table".to_owned())?;
    for (name, database) in databases {
        let database = database
            .as_table()
            .ok_or_else(|| format!("database `{name}` must be a table"))?;
        let (provenance, _) = crate::composition::inspect_marker(database);
        let configured_provider = match provenance {
            crate::composition::ResourceProvenance::ManagedBy { module_id }
            | crate::composition::ResourceProvenance::AdoptedBy { module_id } => {
                module_id.strip_prefix("database.").map(str::to_owned)
            }
            crate::composition::ResourceProvenance::PreExistingExternal => {
                let url = database.get("url").and_then(Item::as_str).ok_or_else(|| {
                    format!("database `{name}` has no URL to identify its provider")
                })?;
                let id = DatabaseId::new(name.to_owned()).map_err(|error| {
                    format!("database `{name}` has an invalid identity: {error}")
                })?;
                Some(
                    crate::composition::resolve_database_provider(&id, url, None).map_err(
                        |error| {
                            format!("database `{name}` provider could not be resolved: {error}")
                        },
                    )?,
                )
            }
            crate::composition::ResourceProvenance::Unknown => {
                return Err(format!(
                    "database `{name}` has unknown ownership; inspect it before removing a provider"
                ));
            }
        };
        let Some(configured_provider) = configured_provider else {
            return Err(format!(
                "database `{name}` has an unresolved provider; remove or explicitly classify it before uninstalling a provider"
            ));
        };
        if configured_provider == provider {
            return Err(format!(
                "database instance `{name}` still uses `{provider}`; remove its configuration first"
            ));
        }
    }
    Ok(())
}
