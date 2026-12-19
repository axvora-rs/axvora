use std::{
    future::Future,
    net::{IpAddr, SocketAddr},
    path::Path,
    time::{Duration, Instant},
};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Request, Uri};
use hyper_util::rt::TokioIo;
use serde_json::Value;
use tokio::{fs::File, io::AsyncReadExt, net::TcpStream, task::JoinHandle, time::timeout};

use super::super::cli::ApiMethod;

pub(super) struct ApiResponse {
    pub(super) status: u16,
    pub(super) diagnostics: Option<super::diagnostics::Measurements>,
    pub(super) duration_ms: u64,
    pub(super) body_bytes: u64,
    pub(super) headers_and_body: String,
}

struct ConnectionTask(Option<JoinHandle<Result<(), hyper::Error>>>);

impl ConnectionTask {
    fn spawn(connection: impl Future<Output = Result<(), hyper::Error>> + Send + 'static) -> Self {
        Self(Some(tokio::spawn(connection)))
    }

    async fn stop(mut self) -> Result<(), String> {
        let Some(task) = self.0.take() else {
            return Ok(());
        };
        task.abort();
        match task.await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(format!(
                "HTTP connection failed while shutting down: {error}"
            )),
            Err(error) if error.is_cancelled() => Ok(()),
            Err(error) => Err(format!("HTTP connection task failed: {error}")),
        }
    }
}

impl Drop for ConnectionTask {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}

pub(crate) async fn probe(address: SocketAddr, path: &str) -> Result<(), String> {
    let url = format!("http://{address}{path}");
    let uri = validate_request(ApiMethod::Get, &url, None)?;
    let response = run_request(ApiMethod::Get, uri, None, None).await?;
    if response.status != 200 {
        return Err(format!(
            "readiness endpoint returned HTTP {}",
            response.status
        ));
    }
    Ok(())
}

pub(crate) const REQUEST_BODY_LIMIT: usize = 1_048_576;
const RESPONSE_BODY_LIMIT: usize = 1_048_576;

pub(crate) fn validate_request(
    _method: ApiMethod,
    url: &str,
    body: Option<&[u8]>,
) -> Result<Uri, String> {
    let uri: Uri = url
        .parse()
        .map_err(|error| format!("invalid request URL: {error}"))?;
    let authority = uri
        .authority()
        .ok_or_else(|| "request URL must include a loopback host and port".to_owned())?;
    let host = uri
        .host()
        .ok_or_else(|| "request URL must include a loopback host".to_owned())?;
    let ip = host
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .map_err(|_| {
            "API Playground requests are restricted to loopback IP addresses".to_owned()
        })?;
    if uri.scheme_str() != Some("http") || !ip.is_loopback() || authority.as_str().contains('@') {
        return Err("API Playground accepts plain HTTP URLs on loopback only; credentials, TLS endpoints, and external hosts are rejected".to_owned());
    }
    if authority.port_u16().is_none() {
        return Err("request URL must include an explicit port".to_owned());
    }
    if body.is_some_and(|body| body.len() > REQUEST_BODY_LIMIT) {
        return Err(format!(
            "request body exceeds the {} byte limit",
            REQUEST_BODY_LIMIT
        ));
    }
    if let Some(body) = body {
        serde_json::from_slice::<Value>(body)
            .map_err(|error| format!("request body must be valid JSON: {error}"))?;
    }
    Ok(uri)
}

pub(crate) async fn read_request_body(path: Option<&Path>) -> Result<Option<Vec<u8>>, String> {
    let Some(path) = path else { return Ok(None) };
    let file = File::open(path)
        .await
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let mut body = Vec::new();
    file.take((REQUEST_BODY_LIMIT + 1) as u64)
        .read_to_end(&mut body)
        .await
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if body.len() > REQUEST_BODY_LIMIT {
        return Err(format!(
            "request body exceeds the {REQUEST_BODY_LIMIT} byte limit"
        ));
    }
    Ok(Some(body))
}

pub(super) async fn run_request(
    method: ApiMethod,
    uri: Uri,
    body: Option<Bytes>,
    debug_id: Option<&str>,
) -> Result<ApiResponse, String> {
    let ip = uri
        .host()
        .ok_or_else(|| "request URL has no host".to_owned())?
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .map_err(|error| format!("invalid loopback IP: {error}"))?;
    let port = uri
        .port_u16()
        .ok_or_else(|| "request URL must include an explicit port".to_owned())?;
    let address = SocketAddr::new(ip, port);
    let path = uri.path_and_query().map_or("/", |value| value.as_str());
    let authority = uri
        .authority()
        .ok_or_else(|| "request URL has no authority".to_owned())?;
    let mut builder = Request::builder()
        .method(method.as_str())
        .uri(path)
        .header(hyper::header::HOST, authority.as_str());
    if let Some(id) = debug_id {
        builder = builder.header("x-axvora-debug-id", id);
    }
    if body.is_some() {
        builder = builder.header(hyper::header::CONTENT_TYPE, "application/json");
    }
    let request = builder
        .body(Full::new(body.unwrap_or_default()))
        .map_err(|error| format!("invalid HTTP request: {error}"))?;
    let started = Instant::now();
    let stream = timeout(Duration::from_secs(2), TcpStream::connect(address))
        .await
        .map_err(|_| "connection timed out after 2 seconds".to_owned())?
        .map_err(|error| format!("could not connect to {address}: {error}"))?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|error| format!("HTTP handshake failed: {error}"))?;
    let connection = ConnectionTask::spawn(connection);
    let response = match timeout(Duration::from_secs(10), sender.send_request(request)).await {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            return Err(stop_connection_with_error(
                connection,
                format!("API request failed: {error}"),
            )
            .await);
        }
        Err(_) => {
            return Err(stop_connection_with_error(
                connection,
                "API request timed out after 10 seconds".to_owned(),
            )
            .await);
        }
    };
    let diagnostics = debug_id.and_then(|id| {
        let header = response.headers().get("x-axvora-debug")?.to_str().ok()?;
        super::diagnostics::parse(header, id)
    });
    let status = response.status().as_u16();
    let mut rendered = format!(
        "HTTP {status} {}\r\n",
        response.status().canonical_reason().unwrap_or("")
    );
    for (name, value) in response.headers() {
        rendered.push_str(name.as_str());
        rendered.push_str(": ");
        rendered.push_str(value.to_str().unwrap_or("<binary header>"));
        rendered.push_str("\r\n");
    }
    rendered.push_str("\r\n");
    let mut response_body = response.into_body();
    let mut bytes = Vec::new();
    let body_result = timeout(Duration::from_secs(10), async {
        while let Some(frame) = response_body.frame().await {
            let frame = frame.map_err(|error| format!("failed reading API response: {error}"))?;
            if let Some(data) = frame.data_ref() {
                if bytes.len().saturating_add(data.len()) > RESPONSE_BODY_LIMIT {
                    return Err(format!(
                        "API response exceeds the {RESPONSE_BODY_LIMIT} byte limit"
                    ));
                }
                bytes.extend_from_slice(data);
            }
        }
        Ok::<(), String>(())
    })
    .await;
    if let Err(error) = match body_result {
        Ok(result) => result,
        Err(_) => Err("API response timed out after 10 seconds".to_owned()),
    } {
        return Err(stop_connection_with_error(connection, error).await);
    }
    let body_bytes = bytes.len() as u64;
    rendered.push_str(&String::from_utf8_lossy(&bytes));
    connection.stop().await?;
    Ok(ApiResponse {
        diagnostics,
        status,
        duration_ms: started.elapsed().as_millis() as u64,
        body_bytes,
        headers_and_body: rendered,
    })
}

async fn stop_connection_with_error(connection: ConnectionTask, error: String) -> String {
    match connection.stop().await {
        Ok(()) => error,
        Err(cleanup) => format!("{error}; connection cleanup failed: {cleanup}"),
    }
}
