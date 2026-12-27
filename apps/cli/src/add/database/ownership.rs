use toml_edit::{Array, DocumentMut, Item, Table, value};

use crate::composition::CargoFeatureBaseline;

const OWNERSHIP_KEY: &str = "database-providers";

pub(super) fn feature_operation(provider: &str) -> String {
    format!("add-database-provider-{provider}")
}

#[derive(Clone, Debug)]
pub(super) struct ProviderOwnership {
    pub(super) baseline: CargoFeatureBaseline,
    pub(super) registration_added: bool,
    pub(super) import_added: bool,
}

pub(super) fn record_install(
    document: &mut DocumentMut,
    provider: &str,
    baseline: &CargoFeatureBaseline,
    registration_added: bool,
    import_added: bool,
) -> Result<(), String> {
    let axvora = metadata_mut(document)?;
    if !axvora.contains_key(OWNERSHIP_KEY) {
        let mut providers = Table::new();
        providers.insert(
            "dependency-was-string",
            value(baseline.dependency_was_string),
        );
        providers.insert(
            "features-field-existed",
            value(baseline.features_field_existed),
        );
        providers.insert("added-features", value(Array::new()));
        providers.insert("required-features", value(Array::new()));
        axvora.insert(OWNERSHIP_KEY, Item::Table(providers));
    }
    let providers = axvora
        .get_mut(OWNERSHIP_KEY)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "database provider ownership metadata is invalid".to_owned())?;
    read_baseline(providers)?;
    if providers.contains_key(provider) {
        return Err(format!(
            "database provider ownership metadata for `{provider}` already exists"
        ));
    }
    let mut ownership = Table::new();
    ownership.insert("registration-added", value(registration_added));
    ownership.insert("import-added", value(import_added));
    providers.insert(provider, Item::Table(ownership));
    providers.sort_values_by(|left, _, right, _| {
        provider_metadata_rank(left.get())
            .cmp(&provider_metadata_rank(right.get()))
            .then_with(|| left.get().cmp(right.get()))
    });
    Ok(())
}

fn provider_metadata_rank(key: &str) -> u8 {
    match key {
        "dependency-was-string" => 0,
        "features-field-existed" => 1,
        _ => 2,
    }
}

pub(super) fn inspect(
    document: &DocumentMut,
    provider: &str,
) -> Result<Option<ProviderOwnership>, String> {
    let Some(providers) = provider_table(document)? else {
        return Ok(None);
    };
    let Some(ownership) = providers.get(provider) else {
        return Ok(None);
    };
    let ownership = ownership
        .as_table()
        .ok_or_else(|| format!("database provider ownership for `{provider}` is invalid"))?;
    for (field, _) in ownership.iter() {
        if !matches!(field, "registration-added" | "import-added") {
            return Err(format!(
                "database provider ownership for `{provider}` contains unsupported field `{field}`"
            ));
        }
    }
    Ok(Some(ProviderOwnership {
        baseline: read_baseline(providers)?,
        registration_added: boolean_field(ownership, "registration-added", provider)?,
        import_added: boolean_field(ownership, "import-added", provider)?,
    }))
}

pub(super) fn remove(
    document: &mut DocumentMut,
    provider: &str,
) -> Result<Option<(ProviderOwnership, bool)>, String> {
    let Some(ownership) = inspect(document, provider)? else {
        return Ok(None);
    };
    let axvora = metadata_mut(document)?;
    let providers = axvora
        .get_mut(OWNERSHIP_KEY)
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "database provider ownership metadata is invalid".to_owned())?;
    providers.remove(provider);
    let last_provider = !providers.iter().any(|(key, item)| {
        !matches!(
            key,
            "dependency-was-string"
                | "features-field-existed"
                | "added-features"
                | "required-features"
        ) && item.is_table()
    });
    if last_provider {
        axvora.remove(OWNERSHIP_KEY);
        if axvora.is_empty() {
            clear_axvora_metadata(document)?;
        }
    }
    Ok(Some((ownership, last_provider)))
}

fn provider_table(document: &DocumentMut) -> Result<Option<&Table>, String> {
    let Some(axvora) = metadata(document)? else {
        return Ok(None);
    };
    let Some(providers) = axvora.get(OWNERSHIP_KEY) else {
        return Ok(None);
    };
    let providers = providers
        .as_table()
        .ok_or_else(|| "database provider ownership metadata is invalid".to_owned())?;
    for (key, item) in providers.iter() {
        if !matches!(
            key,
            "dependency-was-string"
                | "features-field-existed"
                | "added-features"
                | "required-features"
        ) && !item.is_table()
        {
            return Err("database provider ownership metadata is invalid".to_owned());
        }
    }
    Ok(Some(providers))
}

fn read_baseline(providers: &Table) -> Result<CargoFeatureBaseline, String> {
    Ok(CargoFeatureBaseline {
        dependency_was_string: providers
            .get("dependency-was-string")
            .and_then(Item::as_bool)
            .ok_or_else(|| "database provider ownership baseline is invalid".to_owned())?,
        features_field_existed: providers
            .get("features-field-existed")
            .and_then(Item::as_bool)
            .ok_or_else(|| "database provider ownership baseline is invalid".to_owned())?,
    })
}

fn boolean_field(table: &Table, field: &str, provider: &str) -> Result<bool, String> {
    table
        .get(field)
        .and_then(Item::as_bool)
        .ok_or_else(|| format!("database provider ownership for `{provider}` is invalid"))
}

fn metadata(document: &DocumentMut) -> Result<Option<&Table>, String> {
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
        .ok_or_else(|| "package.metadata must be a table".to_owned())?;
    let Some(axvora) = metadata.get("axvora") else {
        return Ok(None);
    };
    axvora
        .as_table()
        .map(Some)
        .ok_or_else(|| "package.metadata.axvora must be a table".to_owned())
}

fn metadata_mut(document: &mut DocumentMut) -> Result<&mut Table, String> {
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

fn clear_axvora_metadata(document: &mut DocumentMut) -> Result<(), String> {
    let package = document
        .get_mut("package")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml package metadata changed during removal".to_owned())?;
    let metadata = package
        .get_mut("metadata")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml package metadata changed during removal".to_owned())?;
    let axvora = metadata
        .get_mut("axvora")
        .and_then(Item::as_table_mut)
        .ok_or_else(|| "Cargo.toml AXVORA metadata changed during removal".to_owned())?;
    if !axvora.is_empty() {
        return Ok(());
    }
    metadata.remove("axvora");
    if metadata.is_empty() {
        package.remove("metadata");
    }
    Ok(())
}
