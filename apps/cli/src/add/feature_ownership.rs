use toml_edit::{Array, DocumentMut, Item, Table, value};

pub(super) fn record(
    document: &mut DocumentMut,
    operation: &str,
    added_features: &[String],
    required_features: Option<&[&str]>,
) -> Result<(), String> {
    let axvora = axvora_metadata_mut(document)?;
    if axvora.contains_key(operation) {
        return Err(format!(
            "Cargo feature ownership metadata `{operation}` already exists"
        ));
    }
    let mut ownership = Table::new();
    let mut added = Array::new();
    for feature in added_features {
        added.push(feature.as_str());
    }
    ownership.insert("added-features", value(added));
    if let Some(required_features) = required_features {
        let mut required = Array::new();
        for feature in required_features {
            required.push(*feature);
        }
        ownership.insert("required-features", value(required));
    }
    axvora.insert(operation, Item::Table(ownership));
    Ok(())
}

pub(super) fn read(
    document: &DocumentMut,
    operation: &str,
    allowed: &[&str],
) -> Result<Option<Vec<String>>, String> {
    let Some(ownership) = operation_table(document, operation)? else {
        return Ok(None);
    };
    let features = ownership
        .get("added-features")
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))?;
    let names = feature_names(features, operation, "added-features")?;
    let mut result = Vec::with_capacity(names.len());
    for name in names {
        if !allowed.iter().any(|allowed| *allowed == name) {
            return Err(format!(
                "Cargo feature ownership metadata `{operation}` contains unknown feature `{name}`"
            ));
        }
        result.push(name);
    }
    Ok(Some(result))
}

pub(super) fn read_required(
    document: &DocumentMut,
    operation: &str,
    allowed: &[&str],
) -> Result<Option<Vec<String>>, String> {
    let Some(ownership) = operation_table(document, operation)? else {
        return Ok(None);
    };
    let Some(required) = ownership.get("required-features") else {
        return Ok(None);
    };
    let result = feature_names(required, operation, "required-features")?;
    if result
        .iter()
        .any(|feature| !allowed.contains(&feature.as_str()))
    {
        return Err(format!(
            "Cargo feature ownership metadata `{operation}` contains an unsupported required feature"
        ));
    }
    Ok(Some(result))
}

/// Releases this operation's features, transferring activation ownership to a
/// remaining operation when it still declares a feature requirement.
pub(super) fn release(
    document: &mut DocumentMut,
    operation: &str,
    allowed: &[&str],
) -> Result<Option<Vec<String>>, String> {
    let Some(added) = read(document, operation, allowed)? else {
        return Ok(None);
    };
    let mut disable = Vec::new();
    for feature in added {
        if !transfer_owner(document, operation, &feature)? {
            disable.push(feature);
        }
    }
    clear(document, operation)?;
    Ok(Some(disable))
}

/// Restores pre-removal ownership during transaction recovery and reverses any
/// ownership transfer made by the interrupted removal.
pub(super) fn restore(
    document: &mut DocumentMut,
    operation: &str,
    added_features: &[String],
    required_features: Option<&[&str]>,
    operation_order: Option<&[String]>,
) -> Result<(), String> {
    for feature in added_features {
        reclaim_owner(document, operation, feature)?;
    }
    record(document, operation, added_features, required_features)?;
    if let Some(operation_order) = operation_order {
        restore_operation_order(document, operation_order)?;
    }
    Ok(())
}

pub(super) fn operation_order(document: &DocumentMut) -> Result<Option<Vec<String>>, String> {
    Ok(axvora_metadata_if_present(document)?.map(|axvora| {
        axvora
            .iter()
            .map(|(operation, _)| operation.to_owned())
            .collect()
    }))
}

fn restore_operation_order(document: &mut DocumentMut, order: &[String]) -> Result<(), String> {
    let axvora = axvora_metadata_mut(document)?;
    let positions = order
        .iter()
        .enumerate()
        .map(|(position, operation)| (operation.as_str(), position))
        .collect::<std::collections::BTreeMap<_, _>>();
    if axvora
        .iter()
        .any(|(operation, _)| !positions.contains_key(operation))
    {
        return Err("Cargo feature ownership order changed during recovery".to_owned());
    }
    axvora.sort_values_by(|left, _, right, _| {
        positions.get(left.get()).cmp(&positions.get(right.get()))
    });
    Ok(())
}

fn reclaim_owner(document: &mut DocumentMut, operation: &str, feature: &str) -> Result<(), String> {
    let Some(axvora) = axvora_metadata_if_present(document)? else {
        return Ok(());
    };
    let mut operations = axvora
        .iter()
        .filter(|(candidate, _)| *candidate != operation)
        .map(|(candidate, _)| candidate.to_owned())
        .collect::<Vec<_>>();
    operations.sort();
    for candidate in operations {
        let target = axvora_metadata(document)?
            .get(&candidate)
            .and_then(Item::as_table)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        let Some(required) = target.get("required-features") else {
            return Err(format!(
                "Cargo feature ownership for `{candidate}` is ambiguous; recovery cannot restore `{operation}`"
            ));
        };
        if !feature_names(required, &candidate, "required-features")?
            .iter()
            .any(|required| required == feature)
        {
            continue;
        }
        let target = axvora_metadata_mut(document)?
            .get_mut(&candidate)
            .and_then(Item::as_table_mut)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        let added = target
            .get_mut("added-features")
            .and_then(Item::as_array_mut)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        let index = added
            .iter()
            .position(|value| value.as_str() == Some(feature));
        if let Some(index) = index {
            added.remove(index);
        }
    }
    Ok(())
}

fn transfer_owner(
    document: &mut DocumentMut,
    operation: &str,
    feature: &str,
) -> Result<bool, String> {
    let mut operations = axvora_metadata(document)?
        .iter()
        .filter(|(candidate, _)| *candidate != operation)
        .map(|(candidate, _)| candidate.to_owned())
        .collect::<Vec<_>>();
    operations.sort();
    for candidate in operations {
        let target = axvora_metadata(document)?
            .get(&candidate)
            .and_then(Item::as_table)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        let Some(required) = target.get("required-features") else {
            return Err(format!(
                "Cargo feature ownership for `{candidate}` is ambiguous; inspect shared features before removing `{operation}`"
            ));
        };
        let required = feature_names(required, &candidate, "required-features")?;
        if !required.iter().any(|required| required == feature) {
            continue;
        }
        let target = axvora_metadata_mut(document)?
            .get_mut(&candidate)
            .and_then(Item::as_table_mut)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        let added = target
            .get_mut("added-features")
            .and_then(Item::as_array_mut)
            .ok_or_else(|| format!("Cargo feature ownership metadata `{candidate}` is invalid"))?;
        if !added.iter().any(|value| value.as_str() == Some(feature)) {
            added.push(feature);
        }
        return Ok(true);
    }
    Ok(false)
}

fn feature_names(item: &Item, operation: &str, field: &str) -> Result<Vec<String>, String> {
    item.as_array()
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))?
        .iter()
        .map(|feature| {
            feature.as_str().map(str::to_owned).ok_or_else(|| {
                format!("Cargo feature ownership metadata `{operation}.{field}` is invalid")
            })
        })
        .collect()
}

fn operation_table<'a>(
    document: &'a DocumentMut,
    operation: &str,
) -> Result<Option<&'a Table>, String> {
    let Some(package) = document.get("package") else {
        return Err("Cargo.toml must contain a [package] table".to_owned());
    };
    let package = package
        .as_table()
        .ok_or_else(|| "Cargo.toml [package] must be a table".to_owned())?;
    let Some(metadata) = package.get("metadata") else {
        return Ok(None);
    };
    let metadata = metadata
        .as_table()
        .ok_or_else(|| "Cargo.toml [package.metadata] must be a table".to_owned())?;
    let Some(axvora) = metadata.get("axvora") else {
        return Ok(None);
    };
    let axvora = axvora
        .as_table()
        .ok_or_else(|| "Cargo.toml [package.metadata.axvora] must be a table".to_owned())?;
    let Some(ownership) = axvora.get(operation) else {
        return Ok(None);
    };
    ownership
        .as_table()
        .map(Some)
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))
}

pub(super) fn clear(document: &mut DocumentMut, operation: &str) -> Result<(), String> {
    let package = document
        .get_mut("package")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))?;
    let metadata = package
        .get_mut("metadata")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))?;
    let axvora = metadata
        .get_mut("axvora")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| format!("Cargo feature ownership metadata `{operation}` is invalid"))?;
    axvora.remove(operation);
    if axvora.is_empty() {
        metadata.remove("axvora");
    }
    if metadata.is_empty() {
        package.remove("metadata");
    }
    Ok(())
}

fn axvora_metadata_mut(document: &mut DocumentMut) -> Result<&mut Table, String> {
    let package = document
        .get_mut("package")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml must contain a [package] table".to_owned())?;
    if !package.contains_key("metadata") {
        package.insert("metadata", Item::Table(Table::new()));
    }
    let metadata = package
        .get_mut("metadata")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "package.metadata must be a table".to_owned())?;
    if !metadata.contains_key("axvora") {
        metadata.insert("axvora", Item::Table(Table::new()));
    }
    metadata
        .get_mut("axvora")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "package.metadata.axvora must be a table".to_owned())
}

fn axvora_metadata(document: &DocumentMut) -> Result<&Table, String> {
    axvora_metadata_if_present(document)?
        .ok_or_else(|| "Cargo feature ownership metadata is invalid".to_owned())
}

fn axvora_metadata_if_present(document: &DocumentMut) -> Result<Option<&Table>, String> {
    let Some(package) = document.get("package") else {
        return Err("Cargo.toml must contain a [package] table".to_owned());
    };
    let package = package
        .as_table()
        .ok_or_else(|| "Cargo.toml [package] must be a table".to_owned())?;
    let Some(metadata) = package.get("metadata") else {
        return Ok(None);
    };
    let metadata = metadata
        .as_table()
        .ok_or_else(|| "Cargo.toml [package.metadata] must be a table".to_owned())?;
    let Some(axvora) = metadata.get("axvora") else {
        return Ok(None);
    };
    axvora
        .as_table()
        .map(Some)
        .ok_or_else(|| "Cargo.toml [package.metadata.axvora] must be a table".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn transfers_added_feature_ownership_until_its_last_module_is_removed()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut document =
            DocumentMut::from_str("[package]\nname = \"app\"\nversion = \"0.1.0\"\n")?;
        record(
            &mut document,
            "add-auth",
            &["security".to_owned()],
            Some(&["security"]),
        )?;
        record(&mut document, "add-observability", &[], Some(&["security"]))?;

        assert_eq!(
            release(&mut document, "add-auth", &["security"])?,
            Some(Vec::new())
        );
        assert_eq!(
            read(&document, "add-observability", &["security"])?,
            Some(vec!["security".to_owned()])
        );
        assert_eq!(
            release(&mut document, "add-observability", &["security"])?,
            Some(vec!["security".to_owned()])
        );
        Ok(())
    }

    #[test]
    fn refuses_ambiguous_legacy_ownership_without_changing_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut document = DocumentMut::from_str(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[package.metadata.axvora.add-auth]\nadded-features = [\"security\"]\n[package.metadata.axvora.add-observability]\nadded-features = []\n",
        )?;
        let before = document.to_string();

        assert!(release(&mut document, "add-auth", &["security"]).is_err());
        assert_eq!(document.to_string(), before);
        Ok(())
    }
}
