use toml_edit::{Array, DocumentMut, Item, value};

use crate::composition::{ApplicationScope, ServiceScope};

pub(super) fn attach_database(
    document: &mut DocumentMut,
    application: &ApplicationScope,
    name: &str,
    service: Option<&str>,
) -> Result<(Option<ServiceScope>, bool, bool), String> {
    let Some(services) = document.get_mut("services").and_then(Item::as_table_mut) else {
        return Ok((None, false, false));
    };
    let target = match service {
        Some(service) => {
            if !services.contains_key(service) {
                return Err(format!("unknown service `{service}`"));
            }
            Some(service.to_owned())
        }
        None => {
            let enabled = services
                .iter()
                .filter(|(_, item)| {
                    item.as_table()
                        .and_then(|table| table.get("enabled"))
                        .and_then(Item::as_bool)
                        .unwrap_or(true)
                })
                .map(|(name, _)| name)
                .collect::<Vec<_>>();
            (enabled.len() == 1).then(|| enabled[0].to_owned())
        }
    };
    let Some(target) = target else {
        return Ok((None, false, false));
    };
    let settings = services
        .get_mut(&target)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("service `{target}` must be a table"))?;
    let service_database_list_added = !settings.contains_key("databases");
    if service_database_list_added {
        settings.insert("databases", value(Array::new()));
    }
    let databases = settings
        .get_mut("databases")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| format!("service `{target}` databases must be an array"))?;
    let reference_added = !databases.iter().any(|value| value.as_str() == Some(name));
    if reference_added {
        databases.push(name);
    }
    Ok((
        Some(ServiceScope {
            application: application.clone(),
            service_id: target,
        }),
        reference_added,
        service_database_list_added,
    ))
}
