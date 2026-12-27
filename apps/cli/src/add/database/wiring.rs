use crate::composition::{DatabaseAddRecovery, database_module, database_modules};

const DATABASE_PROVIDER_MARKER: &str = "let builder = AxvoraBuilder::new().configuration(config)?;";

/// Registers the matching provider in a supported generated application source.
pub(super) fn wire_database_provider_for(
    source: &str,
    provider: &str,
    facade_dependency: &str,
) -> Result<String, String> {
    if database_module(provider).is_none() {
        return Err(format!("unsupported provider `{provider}`"));
    }
    let lines = source.split_inclusive('\n').collect::<Vec<_>>();
    let markers = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.contains(DATABASE_PROVIDER_MARKER).then_some(index))
        .collect::<Vec<_>>();
    if markers.len() != 1 {
        return Err(
            "src/lib.rs must contain exactly one AXVORA builder line; register database providers manually"
                .to_owned(),
        );
    }
    let marker_index = markers[0];
    let mut registered = Vec::new();
    let mut registration_indices = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("register_database_provider") {
            continue;
        }
        let normalized = line.trim();
        let Some(module) = database_modules().find(|module| {
            registration_line(module.id).is_ok_and(|candidate| normalized == candidate)
        }) else {
            return Err(
                "src/lib.rs contains custom database provider wiring; preserve it and register the requested provider manually"
                    .to_owned(),
            );
        };
        registered.push(module.id.to_owned());
        registration_indices.push(index);
    }
    if registration_indices
        .iter()
        .enumerate()
        .any(|(offset, index)| *index != marker_index + 1 + offset)
    {
        return Err(
            "database provider registrations are not adjacent to the AXVORA builder; register providers manually"
                .to_owned(),
        );
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut desired = registered;
    desired.push(provider.to_owned());
    desired.sort_unstable();
    desired.dedup();

    let mut output = String::with_capacity(source.len() + desired.len() * 96);
    for (index, line) in lines.iter().enumerate() {
        if registration_indices.contains(&index) {
            continue;
        }
        output.push_str(line);
        if index == marker_index {
            if !line.ends_with('\n') {
                output.push_str(newline);
            }
            for id in &desired {
                let module =
                    database_module(id).ok_or_else(|| format!("unsupported provider `{id}`"))?;
                output.push_str(&format!(
                    "    let builder = builder.register_database_provider(database::{}::{})?;{newline}",
                    module.provider_module, module.provider_type
                ));
            }
        }
    }
    let crate_name = facade_dependency.replace('-', "_");
    if !has_database_import(&output, &crate_name)? {
        let import = format!("use {crate_name}::{{");
        if output.contains(&import) {
            output = output.replacen(&import, &format!("{import}database, "), 1);
        } else {
            return Err(
                "could not locate the facade import in src/lib.rs; add `database` to the facade import"
                    .to_owned(),
            );
        }
    }
    Ok(output)
}

pub(crate) fn undo_database_provider(
    source: &str,
    action: &DatabaseAddRecovery,
) -> Result<String, String> {
    let crate_name = action.facade_dependency.replace('-', "_");
    let mut lines = source.split_inclusive('\n').collect::<Vec<_>>();
    if action.provider_registration_added {
        let registration = registration_line(&action.provider)?;
        let matches = lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| (line.trim() == registration).then_some(index))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err("journal-managed provider registration is missing or ambiguous".to_owned());
        }
        lines.remove(matches[0]);
    }
    let mut output = lines.concat();
    if action.database_import_added {
        let import_prefix = format!("use {crate_name}::{{database, ");
        if !output.contains(&import_prefix) {
            return Err("journal-managed database import is missing or modified".to_owned());
        }
        output = output.replacen(&import_prefix, &format!("use {crate_name}::{{"), 1);
    }
    Ok(output)
}

pub(super) fn remove_database_provider_for(
    source: &str,
    provider: &str,
    facade_dependency: &str,
    remove_registration: bool,
    remove_import: bool,
) -> Result<String, String> {
    let registration = registration_line(provider)?;
    let mut lines = source.split_inclusive('\n').collect::<Vec<_>>();
    let matches = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| (line.trim() == registration).then_some(index))
        .collect::<Vec<_>>();
    if remove_registration {
        if matches.len() != 1 {
            return Err(format!(
                "AXVORA-owned `{provider}` provider registration is missing or modified; inspect `src/lib.rs` and remove it manually"
            ));
        }
        lines.remove(matches[0]);
    } else if !matches.is_empty() {
        return Err(format!(
            "`{provider}` provider registration is developer-owned; remove it manually before uninstalling this integration"
        ));
    }
    let mut output = lines.concat();
    if remove_import && !output.contains("database::") {
        remove_owned_database_import(&mut output, facade_dependency)?;
    }
    Ok(output)
}

fn remove_owned_database_import(
    source: &mut String,
    facade_dependency: &str,
) -> Result<(), String> {
    let crate_name = facade_dependency.replace('-', "_");
    let alias = "use axvora_db as database;";
    if let Some((index, line)) = source
        .split_inclusive('\n')
        .enumerate()
        .find(|(_, line)| line.trim() == alias)
    {
        let start = source
            .split_inclusive('\n')
            .take(index)
            .map(str::len)
            .sum::<usize>();
        source.replace_range(start..start + line.len(), "");
        return Ok(());
    }
    let prefix = format!("use {crate_name}::{{");
    let Some(start) = source.find(&prefix) else {
        return Err("AXVORA-owned database import is missing or modified".to_owned());
    };
    let body_start = start + prefix.len();
    let Some(relative_end) = source[body_start..].find("};") else {
        return Err("AXVORA facade import is ambiguous; remove it manually".to_owned());
    };
    let body_end = body_start + relative_end;
    let body = &source[body_start..body_end];
    if let Some(relative) = body.find("database,") {
        let from = body_start + relative;
        let token_end = from + "database,".len();
        let to = token_end + usize::from(source[token_end..].starts_with(' '));
        source.replace_range(from..to, "");
    } else if let Some(relative) = body.find(", database") {
        let from = body_start + relative;
        let to = from + ", database".len();
        source.replace_range(from..to, "");
    } else if body.trim() == "database" {
        let line_start = source[..start].rfind('\n').map_or(0, |index| index + 1);
        let line_end = source[body_end + 2..]
            .find('\n')
            .map_or(source.len(), |index| body_end + 2 + index + 1);
        source.replace_range(line_start..line_end, "");
    } else {
        return Err("AXVORA-owned database import is missing or modified".to_owned());
    }
    Ok(())
}

pub(super) fn provider_registration_exists(source: &str, provider: &str) -> Result<bool, String> {
    let registration = registration_line(provider)?;
    Ok(source.lines().any(|line| line.trim() == registration))
}

pub(super) fn database_import_exists(
    source: &str,
    facade_dependency: &str,
) -> Result<bool, String> {
    has_database_import(source, &facade_dependency.replace('-', "_"))
}

fn registration_line(provider: &str) -> Result<String, String> {
    let module =
        database_module(provider).ok_or_else(|| format!("unsupported provider `{provider}`"))?;
    Ok(format!(
        "let builder = builder.register_database_provider(database::{}::{})?;",
        module.provider_module, module.provider_type
    ))
}

#[cfg(test)]
pub(crate) fn wire_database_provider(source: &str, provider: &str) -> Result<String, String> {
    wire_database_provider_for(source, provider, "axvora")
}

fn has_database_import(source: &str, crate_name: &str) -> Result<bool, String> {
    if source.contains("use axvora_db as database;") {
        return Ok(true);
    }
    let import_start = format!("use {crate_name}::{{");
    let Some(start) = source.find(&import_start) else {
        return Ok(false);
    };
    let import = &source[start..];
    let Some(end) = import.find("};") else {
        return Err("could not parse the AXVORA facade import in src/lib.rs".to_owned());
    };
    let names = import[..end]
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_');
    Ok(names.into_iter().any(|name| name == "database"))
}
