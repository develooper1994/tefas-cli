//! Shared, read-only TEFAS v1 query service. This module has no upstream client.

use std::{
    io::ErrorKind,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use axum::{
    Json, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};

use crate::{GlobalArgs, commands::LocalQuery, json_to_text};
use tefas::archive::Archive;

const DATASET: &str = "prices";
const MAX_DAYS: i64 = 3_660;

#[derive(Clone, Copy)]
enum LocalError {
    Input,
    NotFound,
    Method,
    MissingArchive,
    Archive,
    RowLimit,
}

impl LocalError {
    fn problem(self) -> (StatusCode, &'static str, &'static str, Option<&'static str>) {
        match self {
            Self::Input => (
                StatusCode::BAD_REQUEST,
                "Bad Request",
                "invalid_query",
                Some("Invalid dataset query or date range"),
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not Found", "not_found", None),
            Self::Method => (
                StatusCode::METHOD_NOT_ALLOWED,
                "Method Not Allowed",
                "method_not_allowed",
                None,
            ),
            Self::MissingArchive => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Service Unavailable",
                "archive_missing",
                Some("Local archive not found; supply an existing archive via --db or TEFAS_DB"),
            ),
            Self::Archive => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal Server Error",
                "archive_error",
                Some("Local archive could not be used"),
            ),
            Self::RowLimit => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unprocessable Content",
                "row_limit",
                Some("Too many rows; narrow the date range (maximum 1000 rows)"),
            ),
        }
    }

    fn response(self) -> Response {
        let (status, title, code, detail) = self.problem();
        let mut body =
            json!({"type": "about:blank", "title": title, "status": status.as_u16(), "code": code});
        if let Some(detail) = detail {
            body["detail"] = json!(detail);
        }
        let mut response = (status, Json(body)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/problem+json"),
        );
        if status == StatusCode::METHOD_NOT_ALLOWED {
            response
                .headers_mut()
                .insert(header::ALLOW, header::HeaderValue::from_static("GET"));
        }
        response
    }

    fn cli(self) -> anyhow::Error {
        let (_, title, code, detail) = self.problem();
        anyhow::anyhow!("{code}: {}", detail.unwrap_or(title))
    }
}

struct PriceQuery {
    symbol: String,
    from: NaiveDate,
    to: NaiveDate,
}

impl PriceQuery {
    fn new(symbol: &str, from: &str, to: &str) -> Result<Self, LocalError> {
        if !(1..=16).contains(&symbol.len())
            || !symbol
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(LocalError::Input);
        }
        let parse = |raw: &str| {
            let value =
                NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| LocalError::Input)?;
            if raw.len() != 10
                || raw != value.format("%Y-%m-%d").to_string()
                || raw.starts_with("0000")
            {
                return Err(LocalError::Input);
            }
            Ok(value)
        };
        let (from, to) = (parse(from)?, parse(to)?);
        if !(1..=MAX_DAYS).contains(&((to - from).num_days() + 1)) {
            return Err(LocalError::Input);
        }
        Ok(Self {
            symbol: symbol.to_ascii_uppercase(),
            from,
            to,
        })
    }

    fn from_pairs(pairs: &[(String, String)]) -> Result<Self, LocalError> {
        let (mut symbol, mut from, mut to) = (None, None, None);
        for (key, value) in pairs {
            let slot = match key.as_str() {
                "symbol" => &mut symbol,
                "from" => &mut from,
                "to" => &mut to,
                _ => return Err(LocalError::Input),
            };
            if slot.replace(value.as_str()).is_some() {
                return Err(LocalError::Input);
            }
        }
        Self::new(
            symbol.ok_or(LocalError::Input)?,
            from.ok_or(LocalError::Input)?,
            to.ok_or(LocalError::Input)?,
        )
    }
}

fn reader(db: &Path) -> Result<Archive, LocalError> {
    match std::fs::metadata(db) {
        Ok(info) if info.is_file() => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(LocalError::MissingArchive),
        _ => return Err(LocalError::Archive),
    }
    Archive::open_read_only(db).map_err(|_| LocalError::Archive)
}

fn archive_path(db: Option<PathBuf>) -> PathBuf {
    db.or_else(|| std::env::var_os("TEFAS_DB").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("tefas.sqlite"))
}

fn query(db: &Path, args: PriceQuery) -> Result<Value, LocalError> {
    let rows = reader(db)?
        .bounded_price_series(&args.symbol, args.from, args.to)
        .map_err(|_| LocalError::Archive)?
        .ok_or(LocalError::RowLimit)?;
    Ok(json!({
        "api_version": "v1",
        "dataset": DATASET,
        "source": "local",
        "query": {"symbol": args.symbol, "from": args.from.to_string(), "to": args.to.to_string()},
        "coverage": {"state": "unknown"},
        "rows": rows.iter().map(|row| json!({"date": row.date, "price": row.price})).collect::<Vec<_>>(),
    }))
}

pub fn query_cli(global: &GlobalArgs, action: LocalQuery) -> anyhow::Result<()> {
    let LocalQuery::Prices {
        symbol,
        from,
        to,
        db,
        ..
    } = action;
    let args = PriceQuery::new(&symbol, &from, &to).map_err(LocalError::cli)?;
    println!(
        "{}",
        json_to_text(global.pretty, &query(&db, args).map_err(LocalError::cli)?)?
    );
    Ok(())
}

fn status(db: &Path) -> Result<Value, LocalError> {
    // Check the archive shape without scanning rows. Neither price snapshots nor the
    // legacy runs table prove collection coverage or successful completion.
    reader(db)?
        .query_json(
            "SELECT p.code, p.date, p.price, f.name, r.started, r.kind, r.detail
             FROM prices p, funds f, runs r LIMIT 0",
            1,
        )
        .map_err(|_| LocalError::Archive)?;
    Ok(json!({
        "api_version": "v1",
        "dataset": DATASET,
        "source": "local",
        "coverage_days": null,
        "last_run": null,
    }))
}

pub fn status_cli(global: &GlobalArgs, db: Option<PathBuf>) -> anyhow::Result<()> {
    let value = status(&archive_path(db)).map_err(LocalError::cli)?;
    println!("{}", json_to_text(global.pretty, &value)?);
    Ok(())
}

pub fn capabilities() -> Value {
    json!({
        "product": "tefas",
        "api_version": "v1",
        "read_source": "local",
        "datasets": [DATASET],
        "operations": ["getCapabilities", "queryPrices", "getStatus"],
    })
}

type Pairs = Vec<(String, String)>;
async fn get_prices(
    State(db): State<PathBuf>,
    params: Result<Query<Pairs>, QueryRejection>,
) -> Response {
    let args = params
        .map_err(|_| LocalError::Input)
        .and_then(|Query(pairs)| PriceQuery::from_pairs(&pairs));
    let args = match args {
        Ok(args) => args,
        Err(error) => return error.response(),
    };
    match tokio::task::spawn_blocking(move || query(&db, args)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => error.response(),
        Err(_) => LocalError::Archive.response(),
    }
}

async fn get_status(State(db): State<PathBuf>) -> Response {
    match tokio::task::spawn_blocking(move || status(&db)).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => error.response(),
        Err(_) => LocalError::Archive.response(),
    }
}

async fn reject_method() -> Response {
    LocalError::Method.response()
}

fn router(db: PathBuf) -> Router {
    Router::new()
        .route(
            "/v1/capabilities",
            get(|| async { Json(capabilities()) }).head(reject_method),
        )
        .route("/v1/datasets/prices", get(get_prices).head(reject_method))
        .route("/v1/status", get(get_status).head(reject_method))
        .method_not_allowed_fallback(reject_method)
        .fallback(|| async { LocalError::NotFound.response() })
        .with_state(db)
}

pub async fn serve(db: Option<PathBuf>, addr: &str, quiet: bool) -> anyhow::Result<()> {
    let db = archive_path(db);
    let addr: SocketAddr = addr.parse()?;
    anyhow::ensure!(
        addr.ip().is_loopback(),
        "serve --local requires a loopback address"
    );
    let listener = tokio::net::TcpListener::bind(addr).await?;
    if !quiet {
        eprintln!(
            "tefas local API listening on http://{}",
            listener.local_addr()?
        );
    }
    axum::serve(listener, router(db)).await?;
    Ok(())
}
