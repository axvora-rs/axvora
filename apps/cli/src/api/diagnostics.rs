use crate::output::{human_line, stdout_line};
use axvora_core::ServiceId;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Measurements {
    runtime_us: u64,
    invocation: Option<Invocation>,
    queries: Option<QuerySample>,
    #[serde(default)]
    middleware: Vec<Checkpoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Checkpoint {
    stage: String,
    offset_us: u64,
    line: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Invocation {
    service: ServiceId,
    start_us: u64,
    end_us: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct QuerySample {
    observed: Vec<Query>,
    omitted: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Query {
    end_us: u64,
    duration_us: u64,
}

pub(super) fn parse(value: &str, id: &str) -> Option<Measurements> {
    if value.len() > 1024 {
        return None;
    }
    let mut fields = value.split(' ');
    if fields.next()? != "v1" || fields.next()? != id {
        return None;
    }
    let runtime_us = fields.next()?.parse().ok()?;
    let name = fields.next()?;
    let start_us = fields.next()?.parse().ok()?;
    let end_us = fields.next()?.parse().ok()?;
    if name.len() > 128 || start_us > end_us || end_us > runtime_us {
        return None;
    }
    let invocation = match name {
        "-" if start_us == 0 && end_us == 0 => None,
        "-" => return None,
        _ => Some(Invocation {
            service: ServiceId::new(name).ok()?,
            start_us,
            end_us,
        }),
    };
    let mut fields = fields.peekable();
    let mut middleware = Vec::new();
    while fields.peek().is_some_and(|s| s.starts_with("m:")) {
        let mut event = fields.next()?.split(':').skip(1);
        let stage = event.next()?;
        let offset_us = event.next()?.parse().ok()?;
        let line = event.next()?.parse().ok()?;
        if middleware.len() >= 8
            || offset_us > runtime_us
            || line == 0
            || event.next().is_some()
            || !matches!(
                stage,
                "security.enter"
                    | "security.credentials"
                    | "security.verification"
                    | "security.tenant"
                    | "security.denied"
                    | "security.allowed"
                    | "session.enter"
                    | "session.loaded"
                    | "csrf.enter"
                    | "csrf.exempt"
                    | "csrf.allowed"
                    | "csrf.denied"
            )
        {
            return None;
        }
        middleware.push(Checkpoint {
            stage: stage.into(),
            offset_us,
            line,
        });
    }
    let queries = if let Some(count) = fields.next() {
        let omitted = count.parse().ok()?;
        let mut observed = Vec::new();
        for field in fields {
            let (offset, duration) = field.split_once(':')?;
            let end_us = offset.parse().ok()?;
            if observed.len() == 16 || end_us > runtime_us {
                return None;
            }
            observed.push(Query {
                end_us,
                duration_us: duration.parse().ok()?,
            });
        }
        if observed.is_empty() {
            return None;
        }
        Some(QuerySample { observed, omitted })
    } else {
        None
    };
    Some(Measurements {
        runtime_us,
        invocation,
        middleware,
        queries,
    })
}

pub(crate) fn inspect(root: &Path, id: &str, json: bool) -> Result<(), String> {
    let record = super::load_records(root)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("request not found in local history")?;
    let outcome = match record.status {
        400..=499 => "client_error",
        500..=599 => "server_error",
        _ => "response",
    };
    let causes = record
        .diagnostics
        .iter()
        .flat_map(|d| &d.middleware)
        .filter(|m| {
            matches!(
                m.stage.as_str(),
                "security.credentials"
                    | "security.verification"
                    | "security.tenant"
                    | "security.denied"
                    | "csrf.denied"
            )
        })
        .collect::<Vec<_>>();
    if json {
        return stdout_line(
            &serde_json::json!({
                "id":record.id, "method":record.method, "status":record.status, "outcome":outcome,
                "middleware_errors":causes,"client_ms":record.duration_ms, "runtime":record.diagnostics
            })
            .to_string(),
        );
    }
    human_line(&format!(
        "{id}  {}  HTTP {} ({outcome})  {} ms",
        record.method.as_str(),
        record.status,
        record.duration_ms
    ));
    let Some(report) = record.diagnostics else {
        human_line(
            "Runtime diagnostics unavailable. Use --debug with a development host built with request-debug and AXVORA_REQUEST_DEBUG=summary or queries.",
        );
        return Ok(());
    };
    human_line("+0 µs  Runtime received request");
    for event in &report.middleware {
        let module = event.stage.split('.').next().unwrap_or_default();
        human_line(&format!(
            "+{} µs  {} ({module}.rs:{})",
            event.offset_us, event.stage, event.line
        ));
    }
    if let Some(call) = &report.invocation {
        human_line(&format!(
            "+{} µs  Enter service {}",
            call.start_us, call.service
        ));
    }
    if let Some(sample) = report.queries {
        for query in sample.observed {
            human_line(&format!(
                "+{} µs  SQLx query completed ({} µs)",
                query.end_us, query.duration_us
            ));
        }
        if sample.omitted > 0 {
            human_line(&format!("{} additional queries omitted", sample.omitted));
        }
    } else {
        human_line("No query measurements available");
    }
    if let Some(call) = report.invocation {
        human_line(&format!(
            "+{} µs  Service returned ({} µs)",
            call.end_us,
            call.end_us.saturating_sub(call.start_us)
        ));
    } else {
        human_line("No service invocation observed");
    }
    human_line(&format!(
        "+{} µs  Runtime returned response",
        report.runtime_us
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_uncorrelated_or_invalid_measurements() {
        assert!(parse("v1 1 50 accounts 4 48 0 40:12", "1").is_some());
        assert!(parse("v1 1 50 - 0 0 m:csrf.denied:8:135", "1").is_some());
        for value in [
            "v1 1 50 - 0 0 m:secret:8:135",
            "v1 1 50 - 0 0 m:csrf.denied:51:135",
            "v1 2 50 accounts 4 48",
            "v1 1 20 accounts 4 48",
            "v1 1 50 accounts 4 48 0 55:2",
            "v1 1 50 accounts 4 48 secret",
            "v1 1 50 /private 1 2",
        ] {
            assert!(parse(value, "1").is_none());
        }
    }
}
