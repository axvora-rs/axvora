use std::collections::BTreeMap;

use axvora_db::DatabaseConfig;
use toml_edit::{Array, DocumentMut, Item, Table, value};

pub(super) fn standalone_config(
    name: &str,
    databases: &[&DatabaseConfig],
) -> Result<String, String> {
    let mut document = DocumentMut::new();
    let mut application = Table::new();
    application.insert("name", value(name));
    application.insert("environment", value("development"));
    document["application"] = Item::Table(application);

    let mut settings = Table::new();
    settings.insert("enabled", value(true));
    if !databases.is_empty() {
        let mut database_names = Array::new();
        for database in databases {
            database_names.push(database.id.as_str());
        }
        settings.insert("databases", value(database_names));
    }
    let mut services = Table::new();
    services.insert(name, Item::Table(settings));
    document["services"] = Item::Table(services);

    if !databases.is_empty() {
        let mut configured_databases = Table::new();
        for database in databases {
            let provider = database
                .provider_id()
                .map_err(|_| format!("database `{}` needs an explicit driver", database.id))?;
            let driver = if provider == "mariadb" {
                "mysql"
            } else {
                provider
            };
            let mut settings = Table::new();
            settings.insert("driver", value(driver));
            let variable = database_environment_name(name, database.id.as_str());
            settings.insert("url", value(format!("${{{variable}}}")));
            settings.insert(
                "tls_mode",
                value(
                    serde_json::to_string(&database.tls_mode)
                        .map_err(|error| error.to_string())?
                        .trim_matches('"'),
                ),
            );
            settings.insert(
                "max_connections",
                value(i64::from(database.max_connections)),
            );
            settings.insert(
                "acquire_timeout_seconds",
                value(
                    i64::try_from(database.acquire_timeout_seconds).map_err(|_| {
                        format!("database `{}` timeout exceeds supported range", database.id)
                    })?,
                ),
            );
            configured_databases.insert(database.id.as_str(), Item::Table(settings));
        }
        document["databases"] = Item::Table(configured_databases);
    }
    Ok(document.to_string())
}

pub(super) fn extraction_readme(name: &str, databases: &[&DatabaseConfig]) -> String {
    let mut readme = format!(
        "# Extracted {name} service\n\nRun the service with `cargo run --bin axvora-extracted`. This project depends on the local AXVORA checkout until the public facade is published.\n\nThe source service and the monolith remain untouched. Review ownership before switching traffic: service-to-service dependencies and host capabilities are rejected by the extractor. Database URLs are never copied; configure these environment variables for the extracted process:\n"
    );
    if databases.is_empty() {
        readme.push_str("\n- No database dependencies were declared.\n");
    } else {
        for database in databases {
            readme.push_str(&format!(
                "\n- `{}`: `{}`\n",
                database.id,
                database_environment_name(name, database.id.as_str())
            ));
        }
    }
    readme.push_str(
        "\nThe extractor copies service files, including migrations, but does not migrate database contents, change monolith activation, or route traffic. Complete and verify those steps manually before decommissioning the embedded instance.\n",
    );
    readme
}

pub(super) fn database_environment_name(service: &str, database: &str) -> String {
    let normalize = |value: &str| {
        value
            .bytes()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() {
                    (byte as char).to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    };
    format!(
        "AXVORA_{}_{}_DATABASE_URL",
        normalize(service),
        normalize(database)
    )
}

pub(super) fn placeholder_environment(source: &str) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("${") {
        let reference = &remaining[start + 2..];
        let Some(end) = reference.find('}') else {
            break;
        };
        variables.insert(
            reference[..end].to_owned(),
            "axvora-extraction-placeholder://unset".to_owned(),
        );
        remaining = &reference[end + 1..];
    }
    variables
}

pub(super) fn service_struct_name(name: &str) -> String {
    let mut result = String::new();
    for segment in name.split('-') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            result.push(first.to_ascii_uppercase());
            result.extend(chars);
        }
    }
    format!("{result}Service")
}
