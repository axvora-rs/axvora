use axvora_db::{DatabaseConfig, DatabaseId};

use super::database_module;
use super::definitions::supported_database_providers;

/// Checks provider support and compatibility with the declared database URL.
/// Environment references require an explicit provider and are not resolved.
pub(crate) fn resolve_database_provider(
    id: &DatabaseId,
    url: &str,
    requested: Option<&str>,
) -> Result<String, String> {
    if let Some(requested) = requested
        && database_module(requested).is_none()
    {
        return Err(format!(
            "unsupported provider `{requested}`; expected {}",
            supported_database_providers()
        ));
    }
    if url.contains("${") {
        return requested.map(str::to_owned).ok_or_else(|| {
            "an explicit --provider is required when the database URL is an environment reference"
                .to_owned()
        });
    }
    if database_url_has_credentials(url) {
        return Err(
            "database URLs containing credentials must use an environment reference such as ${DATABASE_URL}"
                .to_owned(),
        );
    }
    let config = DatabaseConfig::new(id.clone(), url)
        .map_err(|error| format!("invalid database URL: {error}"))?;
    let detected = config
        .provider_id()
        .map_err(|error| format!("unsupported database URL: {error}"))?
        .to_owned();
    if database_module(&detected).is_none() {
        return Err(format!(
            "provider `{detected}` has no AXVORA facade feature; supported providers: {}",
            supported_database_providers()
        ));
    }
    if let Some(requested) = requested
        && requested != detected
    {
        return Err(format!(
            "provider `{requested}` does not match the URL scheme (`{detected}`)"
        ));
    }
    Ok(detected)
}

fn database_url_has_credentials(url: &str) -> bool {
    let Some((scheme, remainder)) = url.split_once("://") else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("sqlite") {
        return false;
    }
    let authority = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return true;
    }
    let Some((_, query)) = remainder.split_once('?') else {
        return false;
    };
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .any(|(key, value)| {
            !value.is_empty()
                && matches!(
                    key.to_ascii_lowercase().as_str(),
                    "password" | "passwd" | "pwd" | "token" | "access_token" | "secret"
                )
        })
}
