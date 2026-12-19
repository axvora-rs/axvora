use super::sqlite;
pub(super) fn resource_source(
    name: &str,
    type_name: &str,
    database: Option<&str>,
    local: bool,
) -> String {
    let mut source = RESOURCE_TEMPLATE
        .replace(
            "@REPOSITORY@",
            if database.is_some() {
                sqlite::REPOSITORY
            } else {
                MEMORY
            },
        )
        .replace(
            "@START@",
            &database
                .map(|db| sqlite::START.replace("@DATABASE@", &format!("{db:?}")))
                .unwrap_or_default(),
        )
        .replace(
            "@ROUTER@",
            if database.is_some() {
                "let (running, _dir) = crate::start_test().await?; let app = running.router();"
            } else {
                "let app = crate::build_router()?;"
            },
        )
        .replace(
            "@SHUTDOWN@",
            if database.is_some() {
                "running.shutdown().await?;"
            } else {
                ""
            },
        )
        .replace("@ID@", if database.is_some() { "i64" } else { "u64" });
    if local {
        source = source.replace("use axvora::{", "use crate::{");
    }
    if database.is_some() {
        for call in [
            "list()",
            "get(id)",
            "create(name)",
            "update(id, name)",
            "delete(id)",
        ] {
            source = source.replace(
                &format!("repository.{call} {{"),
                &format!("repository.{call}.await {{"),
            );
        }
    }
    source.replace("@NAME@", name).replace("@TYPE@", type_name)
}

pub(super) fn resource_routes(name: &str) -> String {
    format!(
        "id = \"{name}\"\nversion = \"0.1.0\"\n\n[workbench]\ncontract = \"named-resource-v1\"\n\n[[routes]]\nmethod = \"GET\"\npath = \"/{name}\"\n\n[[routes]]\nmethod = \"POST\"\npath = \"/{name}\"\n\n[[routes]]\nmethod = \"GET\"\npath = \"/{name}/{{id}}\"\n\n[[routes]]\nmethod = \"PUT\"\npath = \"/{name}/{{id}}\"\n\n[[routes]]\nmethod = \"DELETE\"\npath = \"/{name}/{{id}}\"\n"
    )
}

const RESOURCE_TEMPLATE: &str = r##"use axvora::{
    axum::{self, extract::{Path, State}, http::StatusCode, response::{IntoResponse, Response}, routing::get, Json, Router},
    HttpService, RouteContract, Service, ServiceDescriptor, ServiceId,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct @TYPE@Record { pub id: @ID@, pub name: String }

#[derive(Debug, Deserialize)]
struct @TYPE@Input { name: String }

@REPOSITORY@
#[derive(Default)]
pub struct @TYPE@Resource { repository: Repository }

#[async_trait::async_trait]
impl Service for @TYPE@Resource {
@START@
    fn descriptor(&self) -> ServiceDescriptor {
        let id = ServiceId::new("@NAME@").unwrap_or_else(|error| panic!("generated service id is valid: {error}"));
        let mut descriptor = ServiceDescriptor::new(id, env!("CARGO_PKG_VERSION"));
        descriptor.routes.extend([
            RouteContract { method: "GET".to_owned(), path: "/@NAME@".to_owned() },
            RouteContract { method: "POST".to_owned(), path: "/@NAME@".to_owned() },
            RouteContract { method: "GET".to_owned(), path: "/@NAME@/{id}".to_owned() },
            RouteContract { method: "PUT".to_owned(), path: "/@NAME@/{id}".to_owned() },
            RouteContract { method: "DELETE".to_owned(), path: "/@NAME@/{id}".to_owned() },
        ]);
        descriptor
    }
}

impl HttpService for @TYPE@Resource {
    fn router(&self) -> Router {
        Router::new()
            .route("/@NAME@", get(list).post(create))
            .route("/@NAME@/{id}", get(read).put(update).delete(delete))
            .with_state(self.repository.clone())
    }
}

async fn list(State(repository): State<Repository>) -> Response {
    match repository.list() {
        Ok(records) => Json(records).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn read(Path(id): Path<@ID@>, State(repository): State<Repository>) -> Response {
    match repository.get(id) {
        Ok(Some(record)) => Json(record).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn create(State(repository): State<Repository>, input: Result<Json<@TYPE@Input>, axum::extract::rejection::JsonRejection>) -> Response {
    let Json(input) = match input {
        Ok(input) => input,
        Err(_) => return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_json"}))).into_response(),
    };
    let name = match validate_name(&input.name) {
        Ok(name) => name,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"error": error}))).into_response(),
    };
    match repository.create(name) {
        Ok(record) => (StatusCode::CREATED, Json(record)).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn update(Path(id): Path<@ID@>, State(repository): State<Repository>, input: Result<Json<@TYPE@Input>, axum::extract::rejection::JsonRejection>) -> Response {
    let Json(input) = match input {
        Ok(input) => input,
        Err(_) => return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_json"}))).into_response(),
    };
    let name = match validate_name(&input.name) {
        Ok(name) => name,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"error": error}))).into_response(),
    };
    match repository.update(id, name) {
        Ok(Some(record)) => Json(record).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn delete(Path(id): Path<@ID@>, State(repository): State<Repository>) -> Response {
    match repository.delete(id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn validate_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() { return Err("name is required") }
    if name.chars().count() > 120 { return Err("name must contain at most 120 characters") }
    if name.chars().any(char::is_control) { return Err("name cannot contain control characters") }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::axum::{body::{Body, to_bytes}, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn resource_crud() -> Result<(), Box<dyn std::error::Error>> {
        @ROUTER@
        for (method, path, body, expected) in [
            ("POST", "/@NAME@", r#"{"name":" "}"#, 422),
            ("POST", "/@NAME@", r#"{"name":"Before"}"#, 201),
            ("GET", "/@NAME@/1", "", 200),
            ("PUT", "/@NAME@/1", r#"{"name":"After"}"#, 200),
            ("GET", "/@NAME@", "", 200),
            ("DELETE", "/@NAME@/1", "", 204),
            ("GET", "/@NAME@/1", "", 404),
        ] {
            let request = Request::builder().method(method).uri(path)
                .header("content-type","application/json").body(Body::from(body))?;
            let response = app.clone().oneshot(request).await?;
            assert_eq!(response.status(), expected, "{method} {path}");
            if method == "GET" && path == "/@NAME@" {
                let bytes = to_bytes(response.into_body(), 4096).await?;
                let rows: serde_json::Value = serde_json::from_slice(&bytes)?;
                assert_eq!(rows, serde_json::json!([{"id":1,"name":"After"}]));
            }
        }
        @SHUTDOWN@
        Ok(())
    }
}
"##;

const MEMORY: &str = r#"use std::{collections::BTreeMap, sync::{Arc, RwLock}};

#[derive(Default)]
struct RepositoryState { next_id: u64, records: BTreeMap<u64, @TYPE@Record> }

#[derive(Clone, Default)]
struct Repository(Arc<RwLock<RepositoryState>>);

impl Repository {
    fn list(&self) -> Result<Vec<@TYPE@Record>, ()> {
        self.0.read().map(|state| state.records.values().cloned().collect()).map_err(|_| ())
    }

    fn get(&self, id: u64) -> Result<Option<@TYPE@Record>, ()> {
        self.0.read().map(|state| state.records.get(&id).cloned()).map_err(|_| ())
    }

    fn create(&self, name: String) -> Result<@TYPE@Record, ()> {
        let mut state = self.0.write().map_err(|_| ())?;
        state.next_id = state.next_id.checked_add(1).ok_or(())?;
        let id = state.next_id;
        let record = @TYPE@Record { id, name };
        state.records.insert(id, record.clone());
        Ok(record)
    }

    fn update(&self, id: u64, name: String) -> Result<Option<@TYPE@Record>, ()> {
        let mut state = self.0.write().map_err(|_| ())?;
        let Some(record) = state.records.get_mut(&id) else { return Ok(None) };
        record.name = name;
        Ok(Some(record.clone()))
    }

    fn delete(&self, id: u64) -> Result<bool, ()> {
        self.0.write().map(|mut state| state.records.remove(&id).is_some()).map_err(|_| ())
    }
}

"#;

#[cfg(test)]
mod tests {
    use super::resource_source;

    #[test]
    fn source_generation_contains_complete_crud_routes_and_compilation_tests() {
        let source = resource_source("accounts", "Accounts", None, false);
        assert!(source.contains("pub struct AccountsRecord"));
        assert!(source.contains("async fn list("));
        assert!(source.contains("async fn create("));
        assert!(source.contains("async fn read("));
        assert!(source.contains("async fn update("));
        assert!(source.contains("async fn delete("));
        assert!(source.contains("/accounts"));
    }
}
