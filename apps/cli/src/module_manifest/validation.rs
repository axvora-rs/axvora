use super::*;

pub(super) fn validate(manifest: &ModuleManifest) -> Result<(), String> {
    if manifest.schema_version != 1 {
        return Err(format!(
            "unsupported module schema_version {}; supported version is 1",
            manifest.schema_version
        ));
    }
    identifier("module id", &manifest.module.id, true)?;
    if manifest.module.name.trim().is_empty() || manifest.module.name.len() > 120 {
        return Err("module name must be non-empty and at most 120 bytes".to_owned());
    }
    if manifest.module.name.chars().any(char::is_control) {
        return Err("module name cannot contain control characters".to_owned());
    }
    if manifest.module.description.trim().is_empty() || manifest.module.description.len() > 2000 {
        return Err("module description must be non-empty and at most 2000 bytes".to_owned());
    }
    if manifest.module.description.chars().any(char::is_control) {
        return Err("module description cannot contain control characters".to_owned());
    }
    if manifest.module.license.trim().is_empty() || manifest.module.license.len() > 128 {
        return Err("module license must be non-empty and at most 128 bytes".to_owned());
    }
    if manifest.module.license.chars().any(char::is_control) {
        return Err("module license cannot contain control characters".to_owned());
    }
    let _kind = manifest.module.kind;
    let version = parse_version(&manifest.module.version, "module version")?;
    let minimum = parse_version(&manifest.compatibility.axvora_min, "AXVORA minimum version")?;
    let maximum = parse_version(
        &manifest.compatibility.axvora_max_exclusive,
        "AXVORA maximum version",
    )?;
    parse_version(&manifest.compatibility.rust_min, "Rust minimum version")?;
    if minimum >= maximum {
        return Err("AXVORA compatibility range must have minimum < maximum exclusive".to_owned());
    }
    if version.0 == 0 && version.1 == 0 {
        return Err("module version must use a non-reserved stable version".to_owned());
    }
    unique(
        "composition scopes",
        manifest
            .composition
            .scopes
            .iter()
            .map(|scope| format!("{scope:?}")),
    )?;
    unique(
        "required capabilities",
        manifest.composition.requires.iter().cloned(),
    )?;
    unique(
        "provided capabilities",
        manifest.composition.provides.iter().cloned(),
    )?;
    unique("conflicts", manifest.composition.conflicts.iter().cloned())?;
    unique(
        "before ordering",
        manifest.composition.before.iter().cloned(),
    )?;
    unique("after ordering", manifest.composition.after.iter().cloned())?;
    for (label, values) in [
        ("required capability", &manifest.composition.requires),
        ("provided capability", &manifest.composition.provides),
    ] {
        for value in values {
            identifier(label, value, false)?;
        }
    }
    if manifest
        .composition
        .requires
        .iter()
        .any(|required| manifest.composition.provides.contains(required))
    {
        return Err("a module cannot require a capability that it provides".to_owned());
    }
    for (label, values) in [
        ("conflict", &manifest.composition.conflicts),
        ("ordering reference", &manifest.composition.before),
        ("ordering reference", &manifest.composition.after),
    ] {
        for value in values {
            identifier(label, value, true)?;
        }
    }
    if manifest
        .composition
        .before
        .iter()
        .any(|reference| manifest.composition.after.contains(reference))
    {
        return Err("a module cannot order another module both before and after itself".to_owned());
    }
    for reference in manifest
        .composition
        .conflicts
        .iter()
        .chain(&manifest.composition.before)
        .chain(&manifest.composition.after)
    {
        if reference == &manifest.module.id {
            return Err("module cannot conflict or order relative to itself".to_owned());
        }
    }
    if manifest.composition.scopes.is_empty() || manifest.composition.provides.is_empty() {
        return Err(
            "module must declare at least one composition scope and one provided capability"
                .to_owned(),
        );
    }
    for (label, length) in [
        ("composition scopes", manifest.composition.scopes.len()),
        ("required capabilities", manifest.composition.requires.len()),
        ("provided capabilities", manifest.composition.provides.len()),
        ("conflicts", manifest.composition.conflicts.len()),
        ("before ordering", manifest.composition.before.len()),
        ("after ordering", manifest.composition.after.len()),
        ("managed resources", manifest.resources.len()),
        ("inputs", manifest.inputs.len()),
        ("verification modes", manifest.lifecycle.verification.len()),
    ] {
        if length > 128 {
            return Err(format!("{label} exceeds the 128 entry limit"));
        }
    }
    unique(
        "managed resource ids",
        manifest
            .resources
            .iter()
            .map(|resource| resource.id.clone()),
    )?;
    for resource in &manifest.resources {
        identifier("managed resource id", &resource.id, false)?;
        let _policy = (
            resource.scope,
            resource.sharing,
            resource.removal,
            resource.drift,
        );
    }
    unique(
        "input ids",
        manifest.inputs.iter().map(|input| input.id.clone()),
    )?;
    for input in &manifest.inputs {
        identifier("input id", &input.id, false)?;
        let _kind = (input.kind, input.required);
    }
    unique(
        "verification modes",
        manifest
            .lifecycle
            .verification
            .iter()
            .map(|mode| format!("{mode:?}")),
    )?;
    if manifest.lifecycle.verification.is_empty() {
        return Err("lifecycle must declare at least one verification mode".to_owned());
    }
    let _boundary = (
        manifest.lifecycle.apply,
        manifest.lifecycle.remove,
        manifest.trust.publisher,
        manifest.trust.artifact,
    );
    Ok(())
}

fn identifier(label: &str, value: &str, module: bool) -> Result<(), String> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment.as_bytes()[0].is_ascii_lowercase()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
        && (!module || value.contains('.'));
    if valid {
        Ok(())
    } else {
        Err(format!(
            "invalid {label}; use lowercase dot-separated identifiers"
        ))
    }
}

fn unique(label: &str, values: impl Iterator<Item = String>) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    if values.into_iter().all(|value| seen.insert(value)) {
        Ok(())
    } else {
        Err(format!("duplicate entry in {label}"))
    }
}

fn parse_version(value: &str, label: &str) -> Result<(u64, u64, u64), String> {
    let parts = value.split('.').collect::<Vec<_>>();
    if parts.len() != 3
        || parts.iter().any(|part| {
            part.is_empty()
                || (part.len() > 1 && part.starts_with('0'))
                || !part.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(format!(
            "{label} must use a stable MAJOR.MINOR.PATCH version"
        ));
    }
    let major = parts[0].parse().map_err(|_| format!("invalid {label}"))?;
    let minor = parts[1].parse().map_err(|_| format!("invalid {label}"))?;
    let patch = parts[2].parse().map_err(|_| format!("invalid {label}"))?;
    Ok((major, minor, patch))
}
