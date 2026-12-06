//! `tefas serve`: a small local HTTP JSON API over the TEFAS operations.
//!
//! Meant for scripts and AI agents that write code ("code act") instead of
//! driving the CLI: every call is a plain HTTP request that returns JSON.
//!
//! ```text
//! GET  /                      route list + usage (machine readable)
//! GET  /health                liveness probe
//! GET  /v1/capabilities       static versioned automation discovery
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

pub(crate) fn describe(op: Operation) -> Value {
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
            {"method": "GET", "path": "/v1/capabilities", "doc": "versioned automation capabilities"},
            {"method": "GET", "path": "/operations", "doc": "list operations with default payloads"},
            {"method": "GET", "path": "/operations/{name}"},
            {"method": "GET", "path": "/query/{name}", "doc": "query params override payload fields, e.g. /query/fonFiyatBilgiGetir?fonKodu=TLY&periyod=12"},
            {"method": "POST", "path": "/query/{name}", "doc": "JSON body overrides payload fields; add ?replace=true to send the body as the whole payload"},
            {"method": "GET", "path": "/fund/{code}", "doc": "parsed fund detail page, e.g. /fund/TLY"},
            {"method": "GET", "path": "/status/{codes}", "doc": "platform status + buy/sell state, comma separated codes, e.g. /status/TLY,AAL (?page=false skips the detail page)"},
            {"method": "GET", "path": "/funds", "doc": "platform fund list, ?status=aktif|kapali|pasif|all"},
            {"method": "GET", "path": "/changes", "doc": "added/removed/renamed/status-changed funds vs the saved registry (datasets/fund-registry.json); ?update=false keeps the saved registry"},
            {"method": "GET", "path": "/screen", "doc": "fund screener: ?q=<Turkish sentence> plus optional type, max_fee, tefas, limit"},
            {"method": "GET", "path": "/similar/{code}", "doc": "most similar portfolios; ?top=10&cheaper=true"},
            {"method": "GET", "path": "/real-return", "doc": "?cpi=31.5&period=1y&type=YAT&codes=A,B&top=25"},
            {"method": "GET", "path": "/flows", "doc": "weekly volume by fund type; ?platform=tefas|befas&year=&week="},
            {"method": "GET", "path": "/graveyard", "doc": "closed/passive funds by founder and year"},
            {"method": "GET", "path": "/history/{code}", "doc": "daily prices; ?months=12"},
            {"method": "GET", "path": "/mcp-tools", "doc": "the MCP tool list (tefas mcp)"}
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

pub(crate) fn capabilities() -> Value {
    json!({
        "product": "tefas",
        "api_version": "v1",
        "read_source": "local",
        "datasets": [],
        "operations": ["getCapabilities"],
    })
}

async fn get_capabilities() -> Json<Value> {
    Json(capabilities())
}

async fn health() -> Json<Value> {
    Json(json!({"ok": true}))
}

async fn list_operations() -> Json<Value> {
    let ops: Vec<Value> = Operation::ALL.iter().copied().map(describe).collect();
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
    let jobs = vec![FundpageJob::new(code.clone(), None)];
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
    match tefas::fundstatus::fund_status(&state.client, &state.base_url, &codes, with_page, 4).await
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
    match tefas::fundstatus::fund_list(&state.client, &state.base_url, filter).await {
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
    match tefas::fundstatus::fund_changes(&state.client, &state.base_url, path, update).await {
        Ok(report) => Json(report.to_json()).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    }
}

fn qbool(q: &HashMap<String, String>, k: &str, default: bool) -> bool {
    q.get(k)
        .map(|v| !matches!(v.as_str(), "false" | "0" | "no" | "hayir"))
        .unwrap_or(default)
}

fn qnum<T: std::str::FromStr>(q: &HashMap<String, String>, k: &str) -> Option<T> {
    q.get(k).and_then(|v| v.trim().parse().ok())
}

fn json_or_502<E: Into<anyhow::Error>>(r: Result<Value, E>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, format!("{:#}", e.into())),
    }
}

fn valid_code(code: &str) -> Option<String> {
    let c = code.trim().to_uppercase();
    (!c.is_empty() && c.len() <= 8 && c.chars().all(|ch| ch.is_ascii_alphanumeric())).then_some(c)
}

async fn screen(State(state): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    let mut query = q
        .get("q")
        .map(|t| tefas::analysis::parse_natural(t))
        .unwrap_or_default();
    if let Some(t) = q.get("type") {
        query.fund_type = Some(t.to_uppercase());
    }
    if let Some(x) = q
        .get("max_fee")
        .and_then(|v| tefas::analysis::parse_tr_number(v))
    {
        query.max_fee = Some(x);
    }
    if q.contains_key("tefas") {
        query.tefas = Some(qbool(&q, "tefas", true));
    }
    query.limit = qnum(&q, "limit").or(query.limit).or(Some(50));
    let f = tefas::analysis::Fetcher::new(&state.client, &state.base_url);
    json_or_502(
        tefas::analysis::screen(&f, &query)
            .await
            .map(|rows| json!({"query": query.to_json(), "count": rows.len(), "funds": rows.iter().map(|r| r.to_json()).collect::<Vec<_>>()})),
    )
}

async fn similar(
    State(state): State<Shared>,
    Path(code): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(code) = valid_code(&code) else {
        return error(StatusCode::BAD_REQUEST, "invalid fund code");
    };
    let f = tefas::analysis::Fetcher::new(&state.client, &state.base_url);
    let top = qnum(&q, "top").unwrap_or(10usize).min(100);
    json_or_502(tefas::analysis::similar(&f, &code, top, qbool(&q, "cheaper", false), &[]).await)
}

async fn real_return(
    State(state): State<Shared>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(cpi) = q
        .get("cpi")
        .and_then(|v| tefas::analysis::parse_tr_number(v))
    else {
        return error(StatusCode::BAD_REQUEST, "cpi (inflation %) is required");
    };
    let Some(period) =
        tefas::analysis::Period::parse(q.get("period").map(String::as_str).unwrap_or("1y"))
    else {
        return error(StatusCode::BAD_REQUEST, "period: 1m 3m 6m ytd 1y 3y 5y");
    };
    let ty = q
        .get("type")
        .cloned()
        .unwrap_or_else(|| "YAT".into())
        .to_uppercase();
    let codes: Vec<String> = q
        .get("codes")
        .map(|c| c.split(',').filter_map(valid_code).collect())
        .unwrap_or_default();
    let f = tefas::analysis::Fetcher::new(&state.client, &state.base_url);
    json_or_502(
        async {
            let table = tefas::analysis::fund_table(&f, &ty).await?;
            let mut rows = tefas::analysis::real_return_table(&table, period, cpi, &codes);
            if codes.is_empty() {
                rows.truncate(qnum(&q, "top").unwrap_or(25));
            }
            Ok::<_, tefas::Error>(json!({"period": period.as_str(), "cpi": cpi, "rows": rows}))
        }
        .await,
    )
}

async fn flows(State(state): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(platform) =
        tefas::analysis::Platform::parse(q.get("platform").map(String::as_str).unwrap_or("tefas"))
    else {
        return error(StatusCode::BAD_REQUEST, "platform: tefas|befas");
    };
    let week = qnum::<i32>(&q, "year").zip(qnum::<u32>(&q, "week"));
    let f = tefas::analysis::Fetcher::new(&state.client, &state.base_url);
    json_or_502(tefas::analysis::flows(&f, platform, week).await)
}

async fn graveyard(State(state): State<Shared>) -> Response {
    json_or_502(tefas::analysis::graveyard(&state.client, &state.base_url).await)
}

async fn history(
    State(state): State<Shared>,
    Path(code): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(code) = valid_code(&code) else {
        return error(StatusCode::BAD_REQUEST, "invalid fund code");
    };
    let months = qnum(&q, "months").unwrap_or(12u32).clamp(1, 120);
    let f = tefas::analysis::Fetcher::new(&state.client, &state.base_url);
    json_or_502(
        f.price_history(&code, months)
            .await
            .map(|p| json!({"code": code, "prices": p.iter().map(|x| json!({"date": x.date, "price": x.price})).collect::<Vec<_>>()})),
    )
}

async fn mcp_tools() -> Json<Value> {
    Json(json!({"tools": crate::mcp::tools()}))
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
        .route("/v1/capabilities", get(get_capabilities))
        .route("/operations", get(list_operations))
        .route("/operations/{name}", get(get_operation))
        .route("/query/{name}", get(query_get).post(query_post))
        .route("/fund/{code}", get(fund_page))
        .route("/status/{codes}", get(fund_status))
        .route("/funds", get(fund_list))
        .route("/changes", get(fund_changes))
        .route("/screen", get(screen))
        .route("/similar/{code}", get(similar))
        .route("/real-return", get(real_return))
        .route("/flows", get(flows))
        .route("/graveyard", get(graveyard))
        .route("/history/{code}", get(history))
        .route("/mcp-tools", get(mcp_tools))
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

    #[tokio::test]
    async fn capability_route_matches_the_cli_contract() -> anyhow::Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let mut cfg = AppConfig::with_defaults();
        cfg.backend = tefas::HttpBackend::Reqwest;
        cfg.base_url = format!("http://{addr}");
        let app = router(NetworkClient::new(&cfg)?, &cfg);
        let task = tokio::spawn(async move { axum::serve(listener, app).await });
        let result = async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(5))
                .build()?;
            let body = client
                .get(format!("http://{addr}/v1/capabilities"))
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            Ok::<Value, anyhow::Error>(serde_json::from_str(&body)?)
        }
        .await;
        task.abort();
        let actual = result?;
        assert_eq!(actual, capabilities());
        assert_eq!(
            actual,
            json!({
                "product": "tefas",
                "api_version": "v1",
                "read_source": "local",
                "datasets": [],
                "operations": ["getCapabilities"],
            })
        );
        Ok(())
    }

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
