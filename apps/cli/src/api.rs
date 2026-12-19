use std::path::Path;

use bytes::Bytes;

use self::{
    history::{persist, request_id},
    transport::run_request,
};
use super::{
    cli::ApiMethod,
    output::{Signal, human_line, human_status, stdout_line},
};

mod contracts;
mod diagnostics;
pub(super) use diagnostics::inspect;
mod history;
mod routes;
#[cfg(test)]
mod tests;
mod transport;

pub(crate) use self::history::{RequestRecord, history_path, load_records};
pub(super) use self::routes::{openapi, routes, sdk};
pub(super) use self::transport::{probe, read_request_body, validate_request};

pub(super) async fn request(
    root: &Path,
    method: ApiMethod,
    url: &str,
    body_file: Option<&Path>,
    save_request: bool,
    debug: bool,
) -> Result<(), String> {
    let body = read_request_body(body_file).await?.map(Bytes::from);
    let uri = validate_request(method, url, body.as_deref())?;
    let id = request_id()?;
    let response = run_request(method, uri, body.clone(), debug.then_some(id.as_str())).await?;
    let record = RequestRecord {
        id,
        diagnostics: response.diagnostics,
        method,
        url: save_request.then(|| url.to_owned()),
        body: if save_request {
            body.as_deref()
                .map(|body| String::from_utf8_lossy(body).into_owned())
        } else {
            None
        },
        status: response.status,
        duration_ms: response.duration_ms,
        response_bytes: response.body_bytes,
    };
    persist(root, record.clone()).await?;
    human_status(
        Signal::Info,
        &format!(
            "{} {} -> {} in {} ms ({} response bytes; request {})",
            record.method.as_str(),
            if save_request {
                "saved request"
            } else {
                "metadata only"
            },
            record.status,
            record.duration_ms,
            record.response_bytes,
            record.id
        ),
    );
    human_line(&super::output::terminal_safe(&response.headers_and_body));
    Ok(())
}

pub(super) fn history(root: &Path) -> Result<(), String> {
    let records = load_records(root)?;
    if records.is_empty() {
        human_line("No API requests saved yet");
        return Ok(());
    }
    for record in records.iter().rev() {
        human_line(&format!(
            "  {}  {:<7} {} -> {} ({} ms, {} bytes)",
            record.id,
            record.method.as_str(),
            if record.url.is_some() {
                "saved request"
            } else {
                "metadata only"
            },
            record.status,
            record.duration_ms,
            record.response_bytes
        ));
    }
    Ok(())
}

pub(super) async fn replay(
    root: &Path,
    id: &str,
    url_override: Option<&str>,
    body_file: Option<&Path>,
) -> Result<(), String> {
    let record = load_records(root)?
        .into_iter()
        .find(|record| record.id == id)
        .ok_or_else(|| format!("API request `{id}` was not found in local history"))?;
    let url = url_override.or(record.url.as_deref()).ok_or_else(|| {
        "this history entry contains metadata only; replay requires --url".to_owned()
    })?;
    if let Some(path) = body_file {
        return request(root, record.method, url, Some(path), false, false).await;
    }
    let body = record
        .body
        .as_deref()
        .map(|body| Bytes::copy_from_slice(body.as_bytes()));
    let uri = validate_request(record.method, url, body.as_deref())?;
    let response = run_request(record.method, uri, body, None).await?;
    persist(
        root,
        RequestRecord {
            id: request_id()?,
            diagnostics: None,
            method: record.method,
            url: None,
            body: None,
            status: response.status,
            duration_ms: response.duration_ms,
            response_bytes: response.body_bytes,
        },
    )
    .await?;
    human_status(
        Signal::Info,
        &format!("Replay returned HTTP {}", response.status),
    );
    human_line(&super::output::terminal_safe(&response.headers_and_body));
    Ok(())
}

pub(super) fn curl_command(
    root: &Path,
    id: &str,
    url: Option<&str>,
    body_file: Option<&Path>,
) -> Result<(), String> {
    let record = load_records(root)?
        .into_iter()
        .find(|record| record.id == id)
        .ok_or_else(|| format!("API request `{id}` was not found in local history"))?;
    let url = url.or(record.url.as_deref()).ok_or_else(|| {
        "this history entry contains metadata only; export requires --url".to_owned()
    })?;
    validate_request(
        record.method,
        url,
        record.body.as_deref().map(str::as_bytes),
    )
    .map_err(|error| format!("saved request is unsafe to export: {error}"))?;
    let mut command = format!(
        "curl --silent --show-error --include --noproxy '*' --proto '=http' --connect-timeout 2 --max-time 10 --max-filesize 1048576 --request {}",
        shell_quote(record.method.as_str())
    );
    if let Some(path) = body_file {
        command.push_str(" --header 'Content-Type: application/json' --data-binary ");
        command.push_str(&shell_quote(&format!("@{}", path.display())));
    } else if let Some(body) = &record.body {
        command.push_str(" --header 'Content-Type: application/json' --data-binary ");
        command.push_str(&shell_quote(body));
    }
    command.push(' ');
    command.push_str(&shell_quote(url));
    stdout_line(&command)?;
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
