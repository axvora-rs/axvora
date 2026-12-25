use super::routes::route_entries;
use super::{openapi, request, validate_request};
use crate::cli::ApiMethod;
use axvora_core::{RouteContract, ServiceDescriptor, ServiceId};
use std::{fs, path::Path};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

#[test]
fn discovers_and_orders_declared_service_routes() {
    let mut service = ServiceDescriptor::new(
        ServiceId::new("catalog").unwrap_or_else(|error| panic!("{error}")),
        "1.0.0",
    );
    service.routes.push(RouteContract::new("POST", "/catalog"));
    service.routes.push(RouteContract::new("GET", "/catalog"));
    let routes = route_entries(&[&service]).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].method, "GET");
    assert_eq!(routes[1].method, "POST");
}

#[test]
fn exports_route_contracts_as_openapi_without_inventing_schemas() {
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    fs::create_dir_all(root.path().join("services/catalog"))
        .unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.path().join("services/catalog/service.toml"),
        "id='catalog'\nversion='1.0.0'\n[[routes]]\nmethod='GET'\npath='/catalog/{id}'\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let output = root.path().join("openapi.json");
    openapi(root.path(), Some(Path::new(&output))).unwrap_or_else(|error| panic!("{error}"));
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(output).unwrap_or_else(|error| panic!("{error}")))
            .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(document["openapi"], "3.1.0");
    assert_eq!(
        document["paths"]["/catalog/{id}"]["get"]["tags"][0],
        "catalog"
    );
    assert!(document["paths"]["/catalog/{id}"]["get"]["requestBody"].is_null());
    assert_eq!(
        document["paths"]["/catalog/{id}"]["get"]["x-axvora-contract"],
        "incomplete"
    );
    assert!(document["paths"]["/catalog/{id}"]["get"]["responses"]["default"].is_object());
}

#[test]
fn exports_named_resource_v1_with_utoipa_schemas() {
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    fs::create_dir_all(root.path().join("services/contacts"))
        .unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        root.path().join("services/contacts/service.toml"),
        "id='contacts'\nversion='1.0.0'\n[workbench]\ncontract='named-resource-v1'\n[[routes]]\nmethod='GET'\npath='/contacts'\n[[routes]]\nmethod='POST'\npath='/contacts'\n[[routes]]\nmethod='GET'\npath='/contacts/{id}'\n[[routes]]\nmethod='PUT'\npath='/contacts/{id}'\n[[routes]]\nmethod='DELETE'\npath='/contacts/{id}'\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let output = root.path().join("openapi.json");
    openapi(root.path(), Some(Path::new(&output))).unwrap_or_else(|error| panic!("{error}"));
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(output).unwrap_or_else(|error| panic!("{error}")))
            .unwrap_or_else(|error| panic!("{error}"));
    let post = &document["paths"]["/contacts"]["post"];
    assert_eq!(post["x-axvora-contract"], "named-resource-v1");
    assert_eq!(
        post["requestBody"]["content"]["application/json"]["schema"]["properties"]["name"]["type"],
        "string"
    );
    let created = &post["responses"]["201"]["content"]["application/json"]["schema"];
    assert_eq!(created["properties"]["id"]["type"], "integer");
    assert_eq!(created["properties"]["name"]["type"], "string");
    let get = &document["paths"]["/contacts/{id}"]["get"];
    assert_eq!(get["parameters"][0]["name"], "id");
    assert_eq!(get["parameters"][0]["schema"]["type"], "integer");
    // no false security claims
    assert!(post.get("security").is_none());
}

#[test]
fn request_validation_restricts_targets_to_explicit_loopback_http() {
    assert!(validate_request(ApiMethod::Get, "http://127.0.0.1:3000/health", None).is_ok());
    for url in [
        "https://127.0.0.1:3000/health",
        "http://example.test/health",
        "http://user:pass@127.0.0.1:3000/health",
        "http://127.0.0.1/health",
    ] {
        assert!(
            validate_request(ApiMethod::Get, url, None).is_err(),
            "accepted {url}"
        );
    }
    assert!(
        validate_request(ApiMethod::Post, "http://127.0.0.1:3000/", Some(b"not-json")).is_err()
    );
}

#[test]
fn curl_export_rejects_tampered_history_methods() {
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let directory = root.path().join(".axvora");
    fs::create_dir(&directory).unwrap_or_else(|error| panic!("{error}"));
    fs::write(
            directory.join("api-history.json"),
            r#"[{"id":"1","method":"GET; touch /tmp/axvora-history-injection","url":"http://127.0.0.1:3000/","body":null,"status":200,"duration_ms":1,"response_bytes":0}]"#,
        )
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(super::curl_command(root.path(), "1", Some("http://127.0.0.1:3000/"), None).is_err());
}

#[test]
fn concurrent_history_writes_do_not_lose_records() {
    use std::sync::{Arc, Barrier};

    let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let root = Arc::new(directory.path().to_path_buf());
    let barrier = Arc::new(Barrier::new(12));
    let writers = (0..12)
        .map(|index| {
            let root = Arc::clone(&root);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                super::history::save_record(
                    &root,
                    super::RequestRecord {
                        diagnostics: None,
                        id: format!("request-{index}"),
                        method: ApiMethod::Get,
                        url: None,
                        body: None,
                        status: 200,
                        duration_ms: index,
                        response_bytes: 0,
                    },
                )
            })
        })
        .collect::<Vec<_>>();
    for writer in writers {
        writer
            .join()
            .unwrap_or_else(|_| panic!("history writer panicked"))
            .unwrap_or_else(|error| panic!("concurrent history write failed: {error}"));
    }
    assert_eq!(
        super::load_records(&root)
            .unwrap_or_else(|error| panic!("{error}"))
            .len(),
        12
    );
}

#[test]
fn oversized_history_is_rejected_before_json_parsing() {
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let directory = root.path().join(".axvora");
    fs::create_dir(&directory).unwrap_or_else(|error| panic!("{error}"));
    fs::write(
        directory.join("api-history.json"),
        vec![b'x'; super::history::HISTORY_BYTES_LIMIT + 1],
    )
    .unwrap_or_else(|error| panic!("write oversized history fixture: {error}"));
    assert!(super::load_records(root.path()).is_err());
}

#[tokio::test]
async fn request_body_file_is_bounded() {
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let body_file = root.path().join("oversized.json");
    fs::write(
        &body_file,
        vec![b' '; super::transport::REQUEST_BODY_LIMIT + 1],
    )
    .unwrap_or_else(|error| panic!("write oversized body fixture: {error}"));
    assert!(super::read_request_body(Some(&body_file)).await.is_err());
}

#[tokio::test]
async fn request_sends_http_and_does_not_save_sensitive_request_data_by_default() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| panic!("bind local test server: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("local test address: {error}"));
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener
            .accept()
            .await
            .unwrap_or_else(|error| panic!("accept test request: {error}"));
        let mut request = vec![0; 4096];
        let count = stream
            .read(&mut request)
            .await
            .unwrap_or_else(|error| panic!("read test request: {error}"));
        let request = String::from_utf8_lossy(&request[..count]);
        assert!(
            request.starts_with("POST /accounts?"),
            "request line: {request:?}"
        );
        assert!(
            request.contains("\"name\":\"Example\""),
            "request body: {request:?}"
        );
        let response = "HTTP/1.1 422 Unprocessable Entity\r\ncontent-type: application/json\r\ncontent-length: 19\r\nconnection: close\r\n\r\n{\"error\":\"invalid\"}";
        stream
            .write_all(response.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("write test response: {error}"));
    });
    let root = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let url = format!("http://{address}/accounts?access_token=secret");
    let body_file = root.path().join("request.json");
    fs::write(&body_file, r#"{"name":"Example","password":"secret"}"#)
        .unwrap_or_else(|error| panic!("write body fixture: {error}"));
    request(
        root.path(),
        ApiMethod::Post,
        &url,
        Some(&body_file),
        false,
        false,
    )
    .await
    .unwrap_or_else(|error| panic!("local API request should succeed: {error}"));
    server
        .await
        .unwrap_or_else(|error| panic!("server task: {error}"));
    let history = fs::read_to_string(root.path().join(".axvora/api-history.json"))
        .unwrap_or_else(|error| panic!("API history file: {error}"));
    assert!(history.contains("422"));
    assert!(history.contains("\"url\": null"));
    assert!(history.contains("\"body\": null"));
    assert!(!history.contains("secret"));
    assert!(!history.contains("invalid"));
}
