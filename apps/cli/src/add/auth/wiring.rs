use crate::composition::authentication_module;

pub(super) fn wire_auth(source: &str) -> Result<String, String> {
    let definition = authentication_module();
    if source.matches("mod resources;").count() != 1 {
        return Err("src/lib.rs must declare `mod resources;` before adding auth".to_owned());
    }
    let configuration = "let builder = AxvoraBuilder::new().configuration(config)?;";
    if source.matches(configuration).count() != 1 {
        return Err(
            "src/lib.rs must contain exactly one AXVORA builder line before adding auth".to_owned(),
        );
    }
    let resources = "let builder = resources::register(builder);";
    let http_registration = ".register_http(";
    if source.matches(resources).count() != 1
        || source.matches(http_registration).count() != 1
        || source.find(configuration) >= source.find(resources)
        || source.find(configuration) >= source.find(http_registration)
    {
        return Err(
            "src/lib.rs must register security before exactly one resource registration and HTTP service; inspect the composition order and integrate authentication manually"
                .to_owned(),
        );
    }
    let wired = source.replacen(
        "mod resources;",
        &format!("mod resources;\n{}", definition.module_marker),
        1,
    );
    Ok(wired.replacen(
        configuration,
        &format!("{configuration}\n{}", definition.security_wiring_marker),
        1,
    ))
}

pub(super) fn unwire_auth(source: &str) -> Result<String, String> {
    let definition = authentication_module();
    let module = format!("\n{}", definition.module_marker);
    let security = format!("\n{}", definition.security_wiring_marker);
    if source.matches(&module).count() != 1 || source.matches(&security).count() != 1 {
        return Err("src/lib.rs auth wiring is incomplete or ambiguous".to_owned());
    }
    Ok(source.replace(&module, "").replace(&security, ""))
}
