//! `tefas serve`: a small local HTTP JSON API over the TEFAS operations.
//!
//! Meant for scripts and AI agents that write code ("code act") instead of
//! driving the CLI: every call is a plain HTTP request that returns JSON.
//!
//! ```text
//! GET  /                      route list + usage (machine readable)
//! GET  /health                liveness probe
//! GET  /operations            every operation with endpoint, description, default payload
//! GET  /operations/{name}     one operation
//! GET  /query/{name}?k=v      run an operation; query params override payload fields
//! POST /query/{name}          run an operation; JSON body fields override payload fields
//!                             (?replace=true sends the body as the whole payload)
//! GET  /fund/{code}           fetch + parse the fund's detail page (fon-detayli-analiz)
//! ```
//!
//! Responses are the raw TEFAS JSON, wrapped as
//! `{"operation": ..., "payload": <sent>, "status": "ok|empty|error", "data": <raw>}`
//! so a caller can see exactly what was sent and whether the answer is usable.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use clap::ValueEnum;
use serde_json::{Value, json};
use tefas::snapshot::{classify, find_operation, operation_name};
use tefas::{AppConfig, FundpageJob, NetworkClient, Operation, run_fundpage_batch};

struct AppState {
    client: NetworkClient,
    base_url: String,
}

type Shared = Arc<AppState>;

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({"error": message.into()}))).into_response()
}

fn describe(op: Operation) -> Value {
    let spec = op.spec();
    json!({
        "name": operation_name(op),
        "endpoint": spec.endpoint,
        "referer": spec.referer,
        "description": op.description(),
        "default_payload": op.default_payload(),
    })
}

/// Turn a query-string value into JSON: numbers, booleans and `null` keep
/// their type, everything else stays a string. Quote a value (`"12"`) to
/// force a string.
pub(crate) fn query_value(raw: &str) -> Value {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        return Value::String(raw[1..raw.len() - 1].to_string());
    }
    match raw {
        "null" => Value::Null,
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => raw
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(raw.to_string())),
    }
}

/// Like [`query_value`], but a field whose default is a string stays a
/// string (TEFAS wants `"hafta":"48"`, not `48`).
pub(crate) fn typed_query_value(default: Option<&Value>, raw: &str) -> Value {
    match default {
        Some(Value::String(_)) if raw != "null" => Value::String(raw.trim_matches('"').to_string()),
        _ => query_value(raw),
    }
}

/// Merge `overrides` into the operation's default payload (top-level keys).
pub(crate) fn build_payload(op: Operation, overrides: &serde_json::Map<String, Value>) -> Value {
    let mut payload = op.default_payload();
    if let Value::Object(obj) = &mut payload {
        for (k, v) in overrides {
            obj.insert(k.clone(), v.clone());
        }
    }
    payload
}

async fn run_operation(state: &AppState, op: Operation, payload: Value) -> Response {
    let spec = op.spec();
    let url = if spec.endpoint.starts_with("http") {
        spec.endpoint.to_string()
    } else {
        format!("{}{}", state.base_url, spec.endpoint)
    };
    match state
        .client
        .post_json_with_referer(&url, spec.referer, &payload)
        .await
    {
        Ok(data) => {
            let (status, message) = classify(&data);
            Json(json!({
                "operation": operation_name(op),
                "payload": payload,
                "status": status.as_str(),
                "message": message,
                "data": data,
            }))
            .into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    }
}

async fn index() -> Json<Value> {
    Json(json!({
        "service": "tefas",
        "description": "Local JSON API over tefas.gov.tr data (funds, prices, returns, TEFAS/BEFAS statistics).",
        "routes": [
            {"method": "GET", "path": "/health"},
            {"method": "GET", "path": "/operations", "doc": "list operations with default payloads"},
            {"method": "GET", "path": "/operations/{name}"},
            {"method": "GET", "path": "/query/{name}", "doc": "query params override payload fields, e.g. /query/fonFiyatBilgiGetir?fonKodu=TLY&periyod=12"},
            {"method": "POST", "path": "/query/{name}", "doc": "JSON body overrides payload fields; add ?replace=true to send the body as the whole payload"},
            {"method": "GET", "path": "/fund/{code}", "doc": "parsed fund detail page, e.g. /fund/TLY"},
            {"method": "GET", "path": "/status/{codes}", "doc": "platform status + buy/sell state, comma separated codes, e.g. /status/TLY,AAL (?page=false skips the detail page)"},
            {"method": "GET", "path": "/funds", "doc": "platform fund list, ?status=aktif|kapali|pasif|all"},
            {"method": "GET", "path": "/changes", "doc": "added/removed/renamed/status-changed funds vs the saved registry (datasets/fund-registry.json); ?update=false keeps the saved registry"}
        ],
        "examples": [
            "GET /query/fonUnvanAra?aramaMetni=tera",
            "GET /query/fonBilgiGetir?fonKodu=TLY",
            "GET /query/fonFiyatBilgiGetir?fonKodu=TLY&periyod=12",
            "POST /query/fonGetiriBazliBilgiGetir {\"fonTipi\":\"EMK\"}",
            "GET /query/getFplUyeBazliIslemHacmi?yil=2026&hafta=48",
            "GET /status/TLY",
            "GET /funds?status=kapali"
        ]
    }))
}

async fn health() -> Json<Value> {
    Json(json!({"ok": true}))
}

async fn list_operations() -> Json<Value> {
    let ops: Vec<Value> = Operation::value_variants()
        .iter()
        .copied()
        .map(describe)
        .collect();
    Json(json!({"operations": ops}))
}

async fn get_operation(Path(name): Path<String>) -> Response {
    match find_operation(&name) {
        Some(op) => Json(describe(op)).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("unknown operation '{name}'")),
    }
}

async fn query_get(
    State(state): State<Shared>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some(op) = find_operation(&name) else {
        return error(StatusCode::NOT_FOUND, format!("unknown operation '{name}'"));
    };
    let defaults = op.default_payload();
    let overrides: serde_json::Map<String, Value> = params
        .iter()
        .map(|(k, v)| (k.clone(), typed_query_value(defaults.get(k), v)))
        .collect();
    run_operation(&state, op, build_payload(op, &overrides)).await
}

async fn query_post(
    State(state): State<Shared>,
    Path(name): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    body: Option<Json<Value>>,
) -> Response {
    let Some(op) = find_operation(&name) else {
        return error(StatusCode::NOT_FOUND, format!("unknown operation '{name}'"));
    };
    let body = body.map(|Json(v)| v).unwrap_or(Value::Null);
    let replace = params
        .get("replace")
        .is_some_and(|v| v == "true" || v == "1");
    let payload = match (&body, replace) {
        (Value::Null, _) => op.default_payload(),
        (_, true) => body.clone(),
        (Value::Object(map), false) => build_payload(op, map),
        _ => {
            return error(
                StatusCode::BAD_REQUEST,
                "body must be a JSON object (or use ?replace=true)",
            );
        }
    };
    run_operation(&state, op, payload).await
}

async fn fund_page(State(state): State<Shared>, Path(code): Path<String>) -> Response {
    let code = code.trim().to_uppercase();
    if code.is_empty() || code.len() > 8 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return error(
            StatusCode::BAD_REQUEST,
            "fund code must be 1-8 letters/digits",
        );
    }
    let jobs = vec![FundpageJob {
        code: code.clone(),
        html_save_dest: None,
    }];
    let mut results = run_fundpage_batch(&state.client, &state.base_url, jobs, 1, 1, true).await;
    match results.pop() {
        Some((_, Ok(value))) => Json(value).into_response(),
        Some((_, Err(e))) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
        None => error(StatusCode::INTERNAL_SERVER_ERROR, "no result"),
    }
}

async fn fund_status(
    State(state): State<Shared>,
    Path(codes): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let codes: Vec<String> = codes
        .split(',')
        .map(|c| c.trim().to_uppercase())
        .filter(|c| !c.is_empty())
        .collect();
    if codes.is_empty()
        || codes.len() > 50
        || codes
            .iter()
            .any(|c| c.len() > 8 || !c.chars().all(|ch| ch.is_ascii_alphanumeric()))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "give 1-50 comma separated fund codes (letters/digits)",
        );
    }
    let with_page = q
        .get("page")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    match crate::fundstatus::fund_status(&state.client, &state.base_url, &codes, with_page, 4).await
    {
        Ok(rows) => Json(Value::Array(rows)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    }
}

async fn fund_list(
    State(state): State<Shared>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let filter = match q.get("status").map(String::as_str).unwrap_or("all") {
        "all" | "" => None,
        other => match tefas::status::PlatformStatus::parse(other) {
            Some(s) => Some(s),
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    format!("unknown status '{other}' (aktif|kapali|pasif|all)"),
                );
            }
        },
    };
    match crate::fundstatus::fund_list(&state.client, &state.base_url, filter).await {
        Ok(rows) => Json(Value::Array(rows)).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    }
}

async fn fund_changes(
    State(state): State<Shared>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let update = q
        .get("update")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let path = std::path::Path::new(REGISTRY_PATH);
    match crate::fundstatus::fund_changes(&state.client, &state.base_url, path, update).await {
        Ok(report) => Json(report.to_json()).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    }
}

/// Registry used by `/changes` (fixed; the HTTP API never writes elsewhere).
const REGISTRY_PATH: &str = "datasets/fund-registry.json";

pub fn router(client: NetworkClient, cfg: &AppConfig) -> Router {
    let state = Arc::new(AppState {
        client,
        base_url: cfg.normalized_base_url(),
    });
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/operations", get(list_operations))
        .route("/operations/{name}", get(get_operation))
        .route("/query/{name}", get(query_get).post(query_post))
        .route("/fund/{code}", get(fund_page))
        .route("/status/{codes}", get(fund_status))
        .route("/funds", get(fund_list))
        .route("/changes", get(fund_changes))
        .with_state(state)
}

pub async fn run(
    client: NetworkClient,
    cfg: AppConfig,
    addr: &str,
    quiet: bool,
) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| anyhow::anyhow!("cannot listen on {addr}: {e}"))?;
    if !quiet {
        eprintln!(
            "tefas API listening on http://{}  (GET / for routes)",
            listener.local_addr()?
        );
    }
    axum::serve(listener, router(client, &cfg)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_keep_types() {
        assert_eq!(query_value("12"), json!(12));
        assert_eq!(query_value("\"12\""), json!("12"));
        assert_eq!(query_value("null"), Value::Null);
        assert_eq!(query_value("true"), json!(true));
        assert_eq!(query_value("TLY"), json!("TLY"));
        assert_eq!(typed_query_value(Some(&json!("2026")), "48"), json!("48"));
        assert_eq!(typed_query_value(Some(&json!(12)), "6"), json!(6));
    }

    #[test]
    fn overrides_merge_into_default_payload() {
        let mut o = serde_json::Map::new();
        o.insert("fonKodu".into(), json!("AAL"));
        let p = build_payload(Operation::FonFiyatBilgiGetir, &o);
        assert_eq!(p["fonKodu"], "AAL");
        assert_eq!(p["dil"], "TR");
    }
}
