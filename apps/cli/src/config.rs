use std::{fs, path::Path};

pub(super) fn load_application_config(
    file: &Path,
) -> Result<axvora_host::ApplicationConfig, String> {
    load_application_config_for_profile(file, None)
}

pub(super) fn load_application_config_for_profile(
    file: &Path,
    profile: Option<&str>,
) -> Result<axvora_host::ApplicationConfig, String> {
    let source =
        fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    axvora_host::ApplicationConfig::parse_for_profile(&source, profile)
        .map_err(|error| format!("{}: {error}", file.display()))
}
