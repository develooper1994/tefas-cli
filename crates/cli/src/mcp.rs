//! Model Context Protocol server over stdio (`tefas mcp`).
//!
//! Newline-delimited JSON-RPC 2.0 on stdin/stdout; logs go to stderr.
//! Every capability of the CLI is a tool: raw operations, fund pages,
//! status, change detection, screening, similarity, real returns, flows,
//! the closed-fund report, price history, portfolio check, bulletin and
//! read-only archive queries.

use std::path::PathBuf;

use serde_json::{Value, json};
use tefas::analysis::{self, Fetcher, Period, Platform, ScreenQuery};
use tefas::snapshot::{classify, find_operation};
use tefas::{NetworkClient, Operation};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const PROTOCOL_VERSION: &str = "2025-06-18";

pub struct Server {
    client: NetworkClient,
    base_url: String,
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }
    })
}

/// Tool definitions advertised by `tools/list`.
pub fn tools() -> Vec<Value> {
    let codes = json!({"type": "array", "items": {"type": "string"}, "description": "Fund codes such as TLY, AAL"});
    let period = json!({"type": "string", "enum": ["1m", "3m", "6m", "ytd", "1y", "3y", "5y"]});
    let fund_type = json!({"type": "string", "enum": ["YAT", "EMK", "BYF"], "description": "YAT securities funds, EMK pension funds, BYF ETFs"});
    let returns = json!({"type": "object", "additionalProperties": {"type": "number"}, "description": "period -> %, e.g. {\"1y\": 50}"});
    vec![
        tool(
            "list_operations",
            "List the raw TEFAS API operations with their default payloads.",
            json!({}),
            &[],
        ),
        tool(
            "query_operation",
            "Run a raw TEFAS API operation. `payload` fields override the default payload (or replace it with replace=true). Statistics periods (yil, hafta, ay) are strings.",
            json!({"name": {"type": "string"}, "payload": {"type": "object"}, "replace": {"type": "boolean"}}),
            &["name"],
        ),
        tool(
            "fund_page",
            "Parsed fund detail page: profile, prices, returns, portfolio, fees, trading status.",
            json!({"code": {"type": "string"}}),
            &["code"],
        ),
        tool(
            "fund_status",
            "Platform status (aktif / isleme_kapali / pasif, since when) and buy/sell open-closed state of funds.",
            json!({"codes": codes, "page": {"type": "boolean", "description": "Read fund pages for the buy/sell state (default true)"}}),
            &["codes"],
        ),
        tool(
            "list_funds",
            "Funds on the TEFAS platform by status.",
            json!({"status": {"type": "string", "enum": ["aktif", "kapali", "pasif", "all"]}}),
            &[],
        ),
        tool(
            "fund_changes",
            "Added, removed, renamed, status-changed funds since the saved registry (first call creates it).",
            json!({"update": {"type": "boolean", "description": "Save the new capture (default true)"}}),
            &[],
        ),
        tool(
            "screen_funds",
            "Find funds. Give a Turkish sentence in `query` (e.g. 'son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta hisse fonları') and/or structured filters.",
            json!({
                "query": {"type": "string"},
                "fund_type": fund_type,
                "categories": {"type": "array", "items": {"type": "string"}},
                "name": {"type": "string"},
                "founder": {"type": "string"},
                "min_return": returns,
                "max_return": returns,
                "max_fee": {"type": "number"},
                "tefas": {"type": "boolean"},
                "min_risk": {"type": "integer"},
                "max_risk": {"type": "integer"},
                "sort": period,
                "limit": {"type": "integer"}
            }),
            &[],
        ),
        tool(
            "similar_funds",
            "Funds with the most similar portfolio allocation; cheaper=true keeps only funds with a lower management fee.",
            json!({"code": {"type": "string"}, "top": {"type": "integer"}, "cheaper": {"type": "boolean"}}),
            &["code"],
        ),
        tool(
            "real_returns",
            "Inflation-adjusted returns. `cpi` is inflation (%) for the same period.",
            json!({"cpi": {"type": "number"}, "period": period, "fund_type": fund_type, "codes": codes, "top": {"type": "integer"}}),
            &["cpi"],
        ),
        tool(
            "money_flows",
            "Weekly trading volume by fund type vs the previous week.",
            json!({"platform": {"type": "string", "enum": ["tefas", "befas"]}, "year": {"type": "integer"}, "week": {"type": "integer"}}),
            &[],
        ),
        tool(
            "graveyard",
            "Closed and passive funds grouped by founder and year.",
            json!({}),
            &[],
        ),
        tool(
            "price_history",
            "Daily price history of a fund.",
            json!({"code": {"type": "string"}, "months": {"type": "integer"}}),
            &["code"],
        ),
        tool(
            "portfolio_check",
            "Value holdings and raise alerts (closed, sell-closed, liquidation, sharp drops).",
            json!({
                "holdings": {"type": "array", "items": {"type": "object", "properties": {"code": {"type": "string"}, "quantity": {"type": "number"}, "cost": {"type": "number"}}, "required": ["code", "quantity"]}},
                "drop": {"type": "number"}
            }),
            &["holdings"],
        ),
        tool(
            "weekly_bulletin",
            "Weekly bulletin in Markdown: top movers, flows (and changes when a registry exists).",
            json!({"top": {"type": "integer"}}),
            &[],
        ),
        tool(
            "archive_query",
            "Read-only SQL on the local archive (TEFAS_DB, default tefas.sqlite). Tables: funds, fund_names, prices(code,date,price,shares,investors,aum), allocations, status_history; views v_latest_prices, v_latest_status.",
            json!({"sql": {"type": "string"}, "limit": {"type": "integer"}}),
            &["sql"],
        ),
    ]
}

fn arg_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn arg_codes(a: &Value, k: &str) -> Vec<String> {
    a.get(k)
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_uppercase())
                .collect()
        })
        .unwrap_or_default()
}

fn period_map(a: &Value, k: &str) -> anyhow::Result<Vec<(Period, f64)>> {
    let mut out = Vec::new();
    if let Some(o) = a.get(k).and_then(Value::as_object) {
        for (p, v) in o {
            out.push((
                Period::parse(p).ok_or_else(|| anyhow::anyhow!("unknown period {p}"))?,
                v.as_f64()
                    .ok_or_else(|| anyhow::anyhow!("{k}.{p} must be a number"))?,
            ));
        }
    }
    Ok(out)
}

/// Build a [`ScreenQuery`] from `screen_funds` arguments.
pub fn screen_query(a: &Value) -> anyhow::Result<ScreenQuery> {
    let mut q = arg_str(a, "query")
        .map(analysis::parse_natural)
        .unwrap_or_default();
    if let Some(t) = arg_str(a, "fund_type") {
        q.fund_type = Some(t.to_uppercase());
    }
    if let Some(c) = a.get("categories").and_then(Value::as_array) {
        q.categories
            .extend(c.iter().filter_map(Value::as_str).map(str::to_string));
    }
    if let Some(n) = arg_str(a, "name") {
        q.name = Some(n.into());
    }
    if let Some(f) = arg_str(a, "founder") {
        q.founder = Some(f.into());
    }
    q.min_return.extend(period_map(a, "min_return")?);
    q.max_return.extend(period_map(a, "max_return")?);
    if let Some(x) = a.get("max_fee").and_then(Value::as_f64) {
        q.max_fee = Some(x);
    }
    if let Some(x) = a.get("tefas").and_then(Value::as_bool) {
        q.tefas = Some(x);
    }
    if let Some(r) = risk_arg(a, "min_risk")? {
        q.min_risk = Some(r);
    }
    if let Some(r) = risk_arg(a, "max_risk")? {
        q.max_risk = Some(r);
    }
    if let Some(p) = arg_str(a, "sort") {
        q.sort = Period::parse(p);
    }
    if a.get("limit").is_some() {
        q.limit = Some(count(a, "limit", 50));
    }
    if q.limit.is_none() {
        q.limit = Some(50);
    }
    Ok(q)
}

fn registry_path() -> PathBuf {
    std::env::var("TEFAS_REGISTRY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("datasets/fund-registry.json"))
}

/// A count argument (`top`, `limit`): non-negative, saturates at `usize::MAX`.
fn count(a: &Value, k: &str, default: usize) -> usize {
    a.get(k)
        .and_then(Value::as_u64)
        .map_or(default, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

/// An integer argument that must fit `T`; out-of-range values are an error,
/// never silently truncated.
fn int_arg<T: TryFrom<i64>>(a: &Value, k: &str) -> anyhow::Result<Option<T>> {
    match a.get(k).and_then(Value::as_i64) {
        None => Ok(None),
        Some(n) => T::try_from(n)
            .map(Some)
            .map_err(|_| anyhow::anyhow!("`{k}` is out of range: {n}")),
    }
}

/// Fund risk level (`riskDegeri`), 1..=7.
fn risk_arg(a: &Value, k: &str) -> anyhow::Result<Option<u8>> {
    match int_arg::<u8>(a, k)? {
        Some(r) if !(1..=7).contains(&r) => anyhow::bail!("`{k}` must be 1-7, got {r}"),
        r => Ok(r),
    }
}

impl Server {
    pub fn new(client: NetworkClient, base_url: String) -> Self {
        Self { client, base_url }
    }

    /// Run one tool with JSON arguments (also used by the Python bindings).
    pub async fn call_tool(&self, name: &str, a: &Value) -> anyhow::Result<Value> {
        let f = Fetcher::new(&self.client, &self.base_url);
        let need = |k: &str| arg_str(a, k).ok_or_else(|| anyhow::anyhow!("missing argument `{k}`"));
        Ok(match name {
            "list_operations" => json!({
                "operations": Operation::ALL
                    .iter()
                    .copied()
                    .map(crate::serve::describe)
                    .collect::<Vec<_>>()
            }),
            "query_operation" => {
                let op_name = need("name")?;
                let op = find_operation(op_name)
                    .ok_or_else(|| anyhow::anyhow!("unknown operation {op_name}"))?;
                let given = a.get("payload").cloned().unwrap_or_else(|| json!({}));
                let data = if a.get("replace").and_then(Value::as_bool) == Some(true) {
                    let spec = op.spec();
                    let url = if spec.endpoint.starts_with("http") {
                        spec.endpoint.to_string()
                    } else {
                        format!("{}{}", self.base_url, spec.endpoint)
                    };
                    self.client
                        .post_json_with_referer(&url, spec.referer, &given)
                        .await?
                } else {
                    f.op(op, given).await?
                };
                let (status, message) = classify(&data);
                json!({"status": status.as_str(), "message": message, "data": data})
            }
            "fund_page" => {
                let code = need("code")?.trim().to_uppercase();
                let jobs = vec![tefas::FundpageJob::new(code, None)];
                let mut r =
                    tefas::run_fundpage_batch(&self.client, &self.base_url, jobs, 1, 1, true).await;
                match r.pop() {
                    Some((_, Ok(v))) => v,
                    Some((_, Err(e))) => return Err(e.into()),
                    None => anyhow::bail!("no result"),
                }
            }
            "fund_status" => {
                let codes = arg_codes(a, "codes");
                if codes.is_empty() || codes.len() > 50 {
                    anyhow::bail!("give 1-50 fund codes");
                }
                let page = a.get("page").and_then(Value::as_bool).unwrap_or(true);
                json!({"funds": tefas::fundstatus::fund_status(&self.client, &self.base_url, &codes, page, 4).await?})
            }
            "list_funds" => {
                let status = match arg_str(a, "status").unwrap_or("all") {
                    "all" | "" => None,
                    s => Some(
                        tefas::status::PlatformStatus::parse(s)
                            .ok_or_else(|| anyhow::anyhow!("unknown status {s}"))?,
                    ),
                };
                json!({"funds": tefas::fundstatus::fund_list(&self.client, &self.base_url, status).await?})
            }
            "fund_changes" => {
                let update = a.get("update").and_then(Value::as_bool).unwrap_or(true);
                tefas::fundstatus::fund_changes(
                    &self.client,
                    &self.base_url,
                    &registry_path(),
                    update,
                )
                .await?
                .to_json()
            }
            "screen_funds" => {
                let q = screen_query(a)?;
                let rows = analysis::screen(&f, &q).await?;
                json!({"query": q.to_json(), "count": rows.len(), "funds": rows.iter().map(|r| r.to_json()).collect::<Vec<_>>()})
            }
            "similar_funds" => {
                let cheaper = a.get("cheaper").and_then(Value::as_bool).unwrap_or(false);
                analysis::similar(&f, need("code")?, count(a, "top", 10), cheaper, &[]).await?
            }
            "real_returns" => {
                let cpi = a
                    .get("cpi")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| anyhow::anyhow!("missing `cpi`"))?;
                let period = Period::parse(arg_str(a, "period").unwrap_or("1y"))
                    .ok_or_else(|| anyhow::anyhow!("bad period"))?;
                let ty = arg_str(a, "fund_type").unwrap_or("YAT").to_uppercase();
                let codes = arg_codes(a, "codes");
                let table = analysis::fund_table(&f, &ty).await?;
                let mut rows = analysis::real_return_table(&table, period, cpi, &codes);
                if codes.is_empty() {
                    rows.truncate(count(a, "top", 25));
                }
                json!({"period": period.as_str(), "cpi": cpi, "note": "TEFAS returns are net of fund expenses.", "rows": rows})
            }
            "money_flows" => {
                let platform = Platform::parse(arg_str(a, "platform").unwrap_or("tefas"))
                    .ok_or_else(|| anyhow::anyhow!("platform: tefas|befas"))?;
                let week = int_arg::<i32>(a, "year")?.zip(int_arg::<u32>(a, "week")?);
                analysis::flows(&f, platform, week).await?
            }
            "graveyard" => analysis::graveyard(&self.client, &self.base_url).await?,
            "price_history" => {
                let code = need("code")?.trim().to_uppercase();
                let p = f
                    .price_history(&code, int_arg::<u32>(a, "months")?.unwrap_or(12))
                    .await?;
                json!({"code": code, "prices": p.iter().map(|x| json!({"date": x.date, "price": x.price})).collect::<Vec<_>>()})
            }
            "portfolio_check" => {
                let holdings: Vec<tefas::portfolio::Holding> = a
                    .get("holdings")
                    .and_then(Value::as_array)
                    .ok_or_else(|| anyhow::anyhow!("missing `holdings`"))?
                    .iter()
                    .filter_map(|h| {
                        Some(tefas::portfolio::Holding::new(
                            h.get("code")?.as_str()?.trim().to_uppercase(),
                            h.get("quantity")?.as_f64()?,
                            h.get("cost").and_then(Value::as_f64),
                        ))
                    })
                    .collect();
                let drop = a.get("drop").and_then(Value::as_f64).unwrap_or(5.0);
                tefas::portfolio::evaluate(&self.client, &self.base_url, &holdings, drop, true)
                    .await?
            }
            "weekly_bulletin" => {
                let reg = registry_path();
                let reg = reg.exists().then_some(reg);
                let (data, md) = tefas::report::bulletin(
                    &self.client,
                    &self.base_url,
                    reg.as_deref(),
                    false,
                    &[],
                    count(a, "top", 10),
                )
                .await?;
                json!({"markdown": md, "data": data})
            }
            "archive_query" => self.archive_query(a)?,
            other => anyhow::bail!("unknown tool `{other}`"),
        })
    }

    #[cfg(feature = "archive")]
    fn archive_query(&self, a: &Value) -> anyhow::Result<Value> {
        let db = std::env::var("TEFAS_DB").unwrap_or_else(|_| "tefas.sqlite".into());
        let sql = arg_str(a, "sql").ok_or_else(|| anyhow::anyhow!("missing argument `sql`"))?;
        let limit = count(a, "limit", 500).min(10_000);
        let ar = tefas::archive::Archive::open_read_only(std::path::Path::new(&db))?;
        Ok(json!({"rows": ar.query_json(sql, limit)?}))
    }

    #[cfg(not(feature = "archive"))]
    fn archive_query(&self, _: &Value) -> anyhow::Result<Value> {
        anyhow::bail!("built without the `archive` feature")
    }

    /// Handle one JSON-RPC message; `None` for notifications.
    pub async fn handle(&self, msg: &Value) -> Option<Value> {
        // Notifications (no id) get no response.
        let id = msg.get("id").cloned()?;
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let requested = msg
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str);
                Ok(json!({
                    "protocolVersion": requested.unwrap_or(PROTOCOL_VERSION),
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "tefas", "title": "TEFAS fund data", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Turkish investment and pension fund data from tefas.gov.tr. Use fund_status for 'işleme kapalı / alım kapalı / satım açık' questions, screen_funds for filtering, similar_funds for cheaper look-alikes and query_operation for anything else. For KAP disclosures use kap-cli.",
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => {
                let name = msg
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let args = msg
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call_tool(name, &args).await {
                    Ok(v) => {
                        let structured = if v.is_object() {
                            v.clone()
                        } else {
                            json!({"result": v})
                        };
                        let text = serde_json::to_string(&v).unwrap_or_default();
                        Ok(
                            json!({"content": [{"type": "text", "text": text}], "structuredContent": structured, "isError": false}),
                        )
                    }
                    Err(e) => Ok(
                        json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
                    ),
                }
            }
            "" => Err((-32600, "invalid request".into())),
            other => Err((-32601, format!("method not found: {other}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
            }
        })
    }
}

/// Serve MCP on stdin/stdout until stdin closes.
pub async fn run(client: NetworkClient, base_url: String) -> anyhow::Result<()> {
    let server = Server::new(client, base_url);
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    eprintln!("tefas MCP server ready ({} tools)", tools().len());
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let mut out = Vec::new();
                for m in &batch {
                    if let Some(r) = server.handle(m).await {
                        out.push(r);
                    }
                }
                (!out.is_empty()).then_some(Value::Array(out))
            }
            Ok(msg) => server.handle(&msg).await,
            Err(e) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}}),
            ),
        };
        if let Some(r) = reply {
            let mut s = serde_json::to_string(&r)?;
            s.push('\n');
            stdout.write_all(s.as_bytes()).await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        let cfg = tefas::AppConfig::default();
        Server::new(
            NetworkClient::new(&cfg).unwrap(),
            "http://127.0.0.1:9".into(),
        )
    }

    #[tokio::test]
    async fn protocol_basics() {
        let s = server();
        let init = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}))
            .await
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(
            s.handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                .await
                .is_none()
        );
        let list = s
            .handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))
            .await
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"fund_status") && names.contains(&"screen_funds"));
        let bad = s
            .handle(&json!({"jsonrpc":"2.0","id":3,"method":"nope"}))
            .await
            .unwrap();
        assert_eq!(bad["error"]["code"], -32601);
        let unknown = s
            .handle(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"zzz","arguments":{}}}))
            .await
            .unwrap();
        assert_eq!(unknown["result"]["isError"], true);
        let ops = s
            .handle(&json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_operations"}}))
            .await
            .unwrap();
        assert_eq!(ops["result"]["isError"], false);
    }

    #[test]
    fn screen_arguments() {
        let q = screen_query(&json!({"query": "hisse fonları", "min_return": {"1y": 50}, "max_fee": 2, "tefas": true})).unwrap();
        assert_eq!(q.categories, vec!["hisse".to_string()]);
        assert_eq!(q.min_return, vec![(Period::Y1, 50.0)]);
        assert_eq!(q.limit, Some(50));
        assert!(screen_query(&json!({"min_return": {"9y": 1}})).is_err());
    }

    #[test]
    fn out_of_range_integers_are_rejected_not_truncated() {
        // 300 as u8 used to become 44 and silently filter on risk 44.
        let q = screen_query(&json!({"min_risk": 2, "max_risk": 6, "limit": 7})).unwrap();
        assert_eq!(
            (q.min_risk, q.max_risk, q.limit),
            (Some(2), Some(6), Some(7))
        );
        for bad in [
            json!({"max_risk": 300}),
            json!({"min_risk": 0}),
            json!({"max_risk": -1}),
        ] {
            assert!(screen_query(&bad).is_err(), "{bad}");
        }
        assert!(int_arg::<u32>(&json!({"months": -3}), "months").is_err());
        assert_eq!(
            int_arg::<u32>(&json!({"months": 6}), "months").unwrap(),
            Some(6)
        );
        assert_eq!(int_arg::<u32>(&json!({}), "months").unwrap(), None);
    }
}
