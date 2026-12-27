use toml_edit::{Array, DocumentMut, InlineTable, Item, Value, value};

use crate::composition::CargoFeatureBaseline;

pub(super) fn enable_feature(document: &mut DocumentMut, feature: &str) -> Result<bool, String> {
    enable_dependency_feature(document, "axvora", feature)
}

pub(crate) fn enable_dependency_feature(
    document: &mut DocumentMut,
    dependency_name: &str,
    feature: &str,
) -> Result<bool, String> {
    let dependencies = document
        .get_mut("dependencies")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml must contain a [dependencies] table".to_owned())?;
    let dependency = dependencies
        .get_mut(dependency_name)
        .ok_or_else(|| "Cargo.toml must declare an `axvora` dependency".to_owned())?;
    match dependency {
        Item::Value(Value::InlineTable(table)) => {
            if !table.contains_key("features") {
                table.insert("features", Value::Array(Array::new()));
            }
            let features = table
                .get_mut("features")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "axvora dependency features must be an array".to_owned())?;
            Ok(push_feature(features, feature))
        }
        Item::Table(table) => {
            if !table.contains_key("features") {
                table.insert("features", value(Array::new()));
            }
            let features = table
                .get_mut("features")
                .and_then(Item::as_array_mut)
                .ok_or_else(|| "axvora dependency features must be an array".to_owned())?;
            Ok(push_feature(features, feature))
        }
        Item::Value(Value::String(version)) => {
            let version = version.clone();
            let mut table = InlineTable::new();
            table.insert("version", Value::String(version));
            let mut features = Array::new();
            features.push(feature);
            table.insert("features", Value::Array(features));
            *dependency = Item::Value(Value::InlineTable(table));
            Ok(true)
        }
        _ => Err("unsupported axvora dependency form in Cargo.toml".to_owned()),
    }
}

pub(crate) fn dependency_has_feature(
    document: &DocumentMut,
    dependency_name: &str,
    feature: &str,
) -> Result<bool, String> {
    let dependencies = document
        .get("dependencies")
        .and_then(Item::as_table)
        .ok_or_else(|| "Cargo.toml must contain a [dependencies] table".to_owned())?;
    let dependency = dependencies
        .get(dependency_name)
        .ok_or_else(|| format!("Cargo.toml must declare `{dependency_name}`"))?;
    let features = match dependency {
        Item::Value(Value::InlineTable(table)) => table.get("features").and_then(Value::as_array),
        Item::Table(table) => table.get("features").and_then(Item::as_array),
        Item::Value(Value::String(_)) => return Ok(false),
        _ => return Err(format!("unsupported `{dependency_name}` dependency form")),
    };
    Ok(features.is_some_and(|features| {
        features
            .iter()
            .any(|candidate| candidate.as_str() == Some(feature))
    }))
}

pub(super) fn disable_feature(document: &mut DocumentMut, feature: &str) -> Result<(), String> {
    disable_dependency_feature(document, "axvora", feature)
}

pub(crate) fn disable_dependency_feature(
    document: &mut DocumentMut,
    dependency_name: &str,
    feature: &str,
) -> Result<(), String> {
    let Some(dependencies) = document
        .get_mut("dependencies")
        .and_then(Item::as_table_mut)
    else {
        return Ok(());
    };
    let Some(dependency) = dependencies.get_mut(dependency_name) else {
        return Ok(());
    };
    let features = match dependency {
        Item::Value(Value::InlineTable(table)) => {
            table.get_mut("features").and_then(Value::as_array_mut)
        }
        Item::Table(table) => table.get_mut("features").and_then(Item::as_array_mut),
        _ => None,
    };
    let Some(features) = features else {
        return Ok(());
    };
    let position = features
        .iter()
        .position(|candidate| candidate.as_str() == Some(feature));
    if let Some(index) = position {
        features.remove(index);
    }
    Ok(())
}

fn push_feature(features: &mut Array, feature: &str) -> bool {
    if !features
        .iter()
        .any(|candidate| candidate.as_str() == Some(feature))
    {
        features.push(feature);
        true
    } else {
        false
    }
}

pub(crate) fn restore_dependency_shape(
    document: &mut DocumentMut,
    dependency_name: &str,
    baseline: &CargoFeatureBaseline,
) -> Result<(), String> {
    let dependency = document
        .get_mut("dependencies")
        .and_then(Item::as_table_mut)
        .and_then(|dependencies| dependencies.get_mut(dependency_name))
        .ok_or_else(|| format!("journal-managed dependency `{dependency_name}` is missing"))?;
    if !baseline.features_field_existed {
        match dependency {
            Item::Value(Value::InlineTable(table)) => {
                table.remove("features");
            }
            Item::Table(table) => {
                table.remove("features");
            }
            _ => {}
        }
    }
    if baseline.dependency_was_string {
        let version = dependency
            .as_inline_table()
            .and_then(|table| table.get("version"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                format!("journal-managed dependency `{dependency_name}` lost its version")
            })?;
        *dependency = Item::Value(Value::from(version.to_owned()));
    }
    Ok(())
}
