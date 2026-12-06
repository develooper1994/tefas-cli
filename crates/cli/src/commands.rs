//! Analysis, archive, portfolio, alert and report subcommands.

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use tefas::analysis::{self, Fetcher, Period, Platform, ScreenQuery};

use super::{GlobalArgs, OutputFormat, build_app_config, get_client, json_to_text};

fn out(
    global: &GlobalArgs,
    format: OutputFormat,
    v: &Value,
    human: impl FnOnce(&Value),
) -> anyhow::Result<()> {
    match format {
        OutputFormat::Json => println!("{}", json_to_text(global.pretty, v)?),
        OutputFormat::Humanize => human(v),
    }
    Ok(())
}

/// Accept `2.5`, `2,5` and `%2,5` for numeric flags.
fn tr_f64(s: &str) -> Result<f64, String> {
    analysis::parse_tr_number(s).ok_or_else(|| format!("not a number: {s}"))
}

fn cell(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => format!("{f:.2}"),
            _ => n.to_string(),
        },
        Value::Bool(b) => if *b { "evet" } else { "hayır" }.into(),
        other => other.to_string(),
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}

/// Print rows as an aligned table: (header, JSON pointer, max width).
pub(crate) fn print_table(rows: &[Value], cols: &[(&str, &str, usize)]) {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            cols.iter()
                .map(|(_, p, w)| truncate(&cell(r.pointer(p).unwrap_or(&Value::Null)), *w))
                .collect()
        })
        .collect();
    let widths: Vec<usize> = cols
        .iter()
        .enumerate()
        .map(|(i, (h, _, _))| {
            cells
                .iter()
                .map(|c| c[i].chars().count())
                .chain(std::iter::once(h.chars().count()))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |vals: Vec<String>| {
        let s: Vec<String> = vals
            .iter()
            .zip(&widths)
            .map(|(v, w)| format!("{v:<w$}"))
            .collect();
        println!("{}", s.join("  ").trim_end());
    };
    line(cols.iter().map(|(h, _, _)| h.to_string()).collect());
    for c in cells {
        line(c);
    }
}

async fn client_for(global: &GlobalArgs) -> anyhow::Result<(tefas::NetworkClient, String)> {
    let cfg = build_app_config(global, false);
    let client = get_client(&cfg).await?;
    Ok((client, cfg.normalized_base_url()))
}

// ── screen ──────────────────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct ScreenArgs {
    /// Turkish sentence, e.g. "son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta işlem gören hisse fonları"
    pub query: Vec<String>,
    /// YAT (yatırım), EMK (emeklilik) or BYF (borsa yatırım fonu)
    #[arg(long = "type")]
    pub fund_type: Option<String>,
    /// Category substring(s), e.g. hisse, altın, para piyasası (repeatable)
    #[arg(long = "category")]
    pub categories: Vec<String>,
    /// Name substring
    #[arg(long)]
    pub name: Option<String>,
    /// Founder code (AKP, TERA...) or name substring
    #[arg(long)]
    pub founder: Option<String>,
    /// Minimum return, PERIOD:PCT (periods: 1m 3m 6m ytd 1y 3y 5y), repeatable
    #[arg(long = "min-return")]
    pub min_return: Vec<String>,
    /// Maximum return, PERIOD:PCT, repeatable
    #[arg(long = "max-return")]
    pub max_return: Vec<String>,
    /// Maximum applied yearly management fee (%)
    #[arg(long, value_parser = tr_f64)]
    pub max_fee: Option<f64>,
    /// Only funds traded on TEFAS
    #[arg(long, conflicts_with = "non_tefas")]
    pub tefas: bool,
    /// Only funds not traded on TEFAS
    #[arg(long)]
    pub non_tefas: bool,
    #[arg(long)]
    pub min_risk: Option<u8>,
    #[arg(long)]
    pub max_risk: Option<u8>,
    /// Sort by this period's return (default 1y)
    #[arg(long)]
    pub sort: Option<String>,
    #[arg(long)]
    pub limit: Option<usize>,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

fn period_pct(s: &str) -> anyhow::Result<(Period, f64)> {
    let (p, v) = s
        .split_once([':', '='])
        .ok_or_else(|| anyhow::anyhow!("expected PERIOD:PCT, got '{s}'"))?;
    Ok((
        Period::parse(p).ok_or_else(|| anyhow::anyhow!("unknown period '{p}'"))?,
        analysis::parse_tr_number(v).ok_or_else(|| anyhow::anyhow!("bad number '{v}'"))?,
    ))
}

impl ScreenArgs {
    pub fn to_query(&self) -> anyhow::Result<ScreenQuery> {
        let mut q = if self.query.is_empty() {
            ScreenQuery::default()
        } else {
            analysis::parse_natural(&self.query.join(" "))
        };
        if let Some(t) = &self.fund_type {
            q.fund_type = Some(t.to_uppercase());
        }
        q.categories.extend(self.categories.iter().cloned());
        q.name = self.name.clone().or(q.name);
        q.founder = self.founder.clone().or(q.founder);
        for m in &self.min_return {
            q.min_return.push(period_pct(m)?);
        }
        for m in &self.max_return {
            q.max_return.push(period_pct(m)?);
        }
        q.max_fee = self.max_fee.or(q.max_fee);
        if self.tefas {
            q.tefas = Some(true);
        }
        if self.non_tefas {
            q.tefas = Some(false);
        }
        q.min_risk = self.min_risk.or(q.min_risk);
        q.max_risk = self.max_risk.or(q.max_risk);
        if let Some(s) = &self.sort {
            q.sort = Some(Period::parse(s).ok_or_else(|| anyhow::anyhow!("unknown period '{s}'"))?);
        }
        q.limit = self.limit.or(q.limit);
        Ok(q)
    }
}

pub async fn screen(global: &GlobalArgs, a: ScreenArgs) -> anyhow::Result<()> {
    let q = a.to_query()?;
    let (client, base) = client_for(global).await?;
    let rows = analysis::screen(&Fetcher::new(&client, &base), &q).await?;
    let v = json!({"query": q.to_json(), "count": rows.len(), "funds": rows.iter().map(|r| r.to_json()).collect::<Vec<_>>()});
    out(global, a.format, &v, |v| {
        eprintln!("filtre: {}", v["query"]);
        let p = q.sort.unwrap_or(Period::Y1).as_str();
        print_table(
            v["funds"].as_array().map(Vec::as_slice).unwrap_or_default(),
            &[
                ("KOD", "/code", 6),
                ("FON", "/name", 48),
                ("KATEGORİ", "/category", 26),
                (&format!("GETİRİ {p}")[..], &format!("/returns/{p}")[..], 10),
                ("ÜCRET", "/fee", 6),
                ("RİSK", "/risk", 4),
                ("TEFAS", "/tefas", 5),
            ],
        );
        eprintln!("{} fon", v["count"]);
    })
}

// ── similar ─────────────────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct SimilarArgs {
    /// Fund code
    pub code: String,
    #[arg(long, default_value_t = 10)]
    pub top: usize,
    /// Only funds with a lower management fee than CODE
    #[arg(long)]
    pub cheaper: bool,
    /// Compare only with these funds (comma separated)
    #[arg(long, value_delimiter = ',')]
    pub with: Vec<String>,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

pub async fn similar(global: &GlobalArgs, a: SimilarArgs) -> anyhow::Result<()> {
    let (client, base) = client_for(global).await?;
    let v = analysis::similar(
        &Fetcher::new(&client, &base),
        &a.code,
        a.top,
        a.cheaper,
        &a.with,
    )
    .await?;
    out(global, a.format, &v, |v| {
        println!(
            "{} {}  ücret: {}  1y: {}",
            cell(&v["code"]),
            cell(&v["name"]),
            cell(&v["fee"]),
            cell(&v["return_1y"])
        );
        for al in v["allocation"].as_array().into_iter().flatten() {
            println!(
                "  {:<36} %{:.2}",
                cell(&al["label"]),
                al["pct"].as_f64().unwrap_or(0.0)
            );
        }
        println!();
        print_table(
            v["similar"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            &[
                ("KOD", "/code", 6),
                ("FON", "/name", 50),
                ("BENZERLİK", "/similarity", 9),
                ("ÖRTÜŞME%", "/overlap_pct", 8),
                ("ÜCRET", "/fee", 6),
                ("1Y", "/return_1y", 8),
            ],
        );
    })
}

// ── real-return ─────────────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct RealReturnArgs {
    /// Fund codes (empty: all funds of --type)
    pub codes: Vec<String>,
    /// Inflation (TÜFE, %) for the same period, e.g. 32.9 for the last 12 months
    #[arg(long, value_parser = tr_f64)]
    pub cpi: f64,
    /// 1m 3m 6m ytd 1y 3y 5y
    #[arg(long, default_value = "1y")]
    pub period: String,
    #[arg(long = "type", default_value = "YAT")]
    pub fund_type: String,
    #[arg(long, default_value_t = 25)]
    pub top: usize,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

pub async fn real_return(global: &GlobalArgs, a: RealReturnArgs) -> anyhow::Result<()> {
    let period = Period::parse(&a.period).ok_or_else(|| anyhow::anyhow!("unknown period"))?;
    let (client, base) = client_for(global).await?;
    let table =
        analysis::fund_table(&Fetcher::new(&client, &base), &a.fund_type.to_uppercase()).await?;
    let mut rows = analysis::real_return_table(&table, period, a.cpi, &a.codes);
    let beating = rows
        .iter()
        .filter(|r| r["beats_inflation"] == json!(true))
        .count();
    let total = rows.len();
    rows.truncate(if a.codes.is_empty() {
        a.top
    } else {
        usize::MAX
    });
    let v = json!({"period": period.as_str(), "cpi": a.cpi, "funds": total, "beating_inflation": beating,
        "note": "TEFAS getirileri fon giderleri düşülmüş (net) getirilerdir; ücret sütunu bilgi içindir.",
        "rows": rows});
    out(global, a.format, &v, |v| {
        print_table(
            v["rows"].as_array().map(Vec::as_slice).unwrap_or_default(),
            &[
                ("KOD", "/code", 6),
                ("FON", "/name", 50),
                ("NOMİNAL%", "/nominal", 9),
                ("REEL%", "/real", 8),
                ("ÜCRET", "/fee", 6),
            ],
        );
        eprintln!(
            "{} fonun {}'i enflasyonu (%{}) geçti. {}",
            v["funds"],
            v["beating_inflation"],
            v["cpi"],
            v["note"].as_str().unwrap_or("")
        );
    })
}

// ── flows ───────────────────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct FlowsArgs {
    /// tefas or befas
    #[arg(long, default_value = "tefas")]
    pub platform: String,
    /// ISO year (default: last completed week)
    #[arg(long, requires = "week")]
    pub year: Option<i32>,
    #[arg(long, requires = "year")]
    pub week: Option<u32>,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

pub async fn flows(global: &GlobalArgs, a: FlowsArgs) -> anyhow::Result<()> {
    let platform =
        Platform::parse(&a.platform).ok_or_else(|| anyhow::anyhow!("platform: tefas|befas"))?;
    let (client, base) = client_for(global).await?;
    let v = analysis::flows(&Fetcher::new(&client, &base), platform, a.year.zip(a.week)).await?;
    out(global, a.format, &v, |v| {
        println!(
            "{} {}. hafta {}: toplam {} TL (önceki haftaya göre {}%)",
            cell(&v["platform"]).to_uppercase(),
            v["week"],
            v["year"],
            cell(&v["total"]),
            cell(&v["total_change_pct"])
        );
        print_table(
            v["by_type"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            &[
                ("FON TÜRÜ", "/fund_type", 40),
                ("HACİM", "/volume", 20),
                ("PAY%", "/share_pct", 6),
                ("DEĞİŞİM%", "/change_pct", 9),
            ],
        );
    })
}

// ── graveyard ───────────────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct GraveyardArgs {
    /// Archive database: adds a closure-risk ranking of active funds
    #[arg(long)]
    pub db: Option<PathBuf>,
    /// Window for the risk score, days
    #[arg(long, default_value_t = 180)]
    pub days: i64,
    #[arg(long, default_value_t = 20)]
    pub top: usize,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

pub async fn graveyard(global: &GlobalArgs, a: GraveyardArgs) -> anyhow::Result<()> {
    let (client, base) = client_for(global).await?;
    #[cfg_attr(not(feature = "archive"), allow(unused_mut))]
    let mut v = analysis::graveyard(&client, &base).await?;
    #[cfg(feature = "archive")]
    if let Some(db) = &a.db {
        let ar = tefas::archive::Archive::open_read_only(db)?;
        v["closure_risk"] = json!(ar.closure_risks(a.days, a.top)?);
    }
    #[cfg(not(feature = "archive"))]
    if a.db.is_some() {
        anyhow::bail!("built without the `archive` feature");
    }
    out(global, a.format, &v, |v| {
        println!(
            "aktif {} · işleme kapalı {} · pasif {}\n",
            v["active"], v["closed"], v["passive"]
        );
        let founders: Vec<Value> = v["by_founder"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(a.top)
            .collect();
        print_table(
            &founders,
            &[
                ("KURUCU", "/founder", 44),
                ("AKTİF", "/active", 5),
                ("KAPALI", "/closed", 6),
                ("PASİF", "/passive", 5),
                ("KAPANMA%", "/closed_share_pct", 8),
            ],
        );
        println!();
        print_table(
            v["by_year"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            &[
                ("YIL", "/year", 4),
                ("KAPALI", "/closed", 6),
                ("PASİF", "/passive", 5),
            ],
        );
        if let Some(r) = v.get("closure_risk").and_then(Value::as_array) {
            println!("\nKapanma riski (son {} gün):", a.days);
            print_table(
                r,
                &[
                    ("KOD", "/code", 6),
                    ("FON", "/name", 44),
                    ("RİSK", "/risk", 5),
                    ("BÜYÜKLÜK→", "/aum_to", 14),
                    ("YATIRIMCI→", "/investors_to", 10),
                ],
            );
        }
    })
}

// ── archive ─────────────────────────────────────────────────────────────────

#[cfg(feature = "archive")]
#[derive(Subcommand, Debug, Clone)]
pub enum LocalQuery {
    /// Read archived daily fund prices from local SQLite (no network)
    Prices {
        #[arg(long)]
        symbol: String,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
        #[arg(long, default_value = "json", value_parser = ["json"])]
        format: String,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ArchiveAction {
    /// Capture today's prices, sizes, investors, allocations and statuses
    Update {
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
        /// Day to capture, YYYYMMDD (default: last business day)
        #[arg(long)]
        date: Option<String>,
    },
    /// Load daily prices for a date range (YYYYMMDD)
    Backfill {
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: Option<String>,
    },
    /// Write every table as CSV (open dataset)
    Export {
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
        #[arg(long, default_value = "dataset")]
        out: PathBuf,
    },
    /// Run a read-only SQL query
    Query {
        sql: String,
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },
    /// Row counts and covered dates
    Stats {
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
    },
    /// Funds that were renamed (from the recorded names)
    Renames {
        #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
        db: PathBuf,
    },
}

#[cfg(feature = "archive")]
pub async fn archive(global: &GlobalArgs, action: ArchiveAction) -> anyhow::Result<()> {
    use tefas::archive::{self as ar, Archive};
    let pretty = global.pretty;
    let print = |v: &Value| -> anyhow::Result<()> {
        println!("{}", json_to_text(pretty, v)?);
        Ok(())
    };
    match action {
        ArchiveAction::Update { db, date } => {
            let (client, base) = client_for(global).await?;
            let mut a = Archive::open(&db)?;
            let r = ar::update(&Fetcher::new(&client, &base), &mut a, date.as_deref()).await?;
            print(&r)?;
        }
        ArchiveAction::Backfill { db, from, to } => {
            let (client, base) = client_for(global).await?;
            let mut a = Archive::open(&db)?;
            let to = to.unwrap_or_else(|| {
                ar::last_business_day(chrono::Local::now().date_naive())
                    .format("%Y%m%d")
                    .to_string()
            });
            let quiet = global.quiet;
            let r = ar::backfill(&Fetcher::new(&client, &base), &mut a, &from, &to, |p| {
                if !quiet {
                    eprintln!("backfill {p}");
                }
            })
            .await?;
            print(&r)?;
        }
        ArchiveAction::Export { db, out } => {
            let a = Archive::open_read_only(&db)?;
            let w = a.export_csv(&out)?;
            print(
                &json!({"dir": out, "tables": w.iter().map(|(t, n)| json!({"table": t, "rows": n})).collect::<Vec<_>>()}),
            )?;
        }
        ArchiveAction::Query { sql, db, limit } => {
            let a = Archive::open_read_only(&db)?;
            print(&Value::Array(a.query_json(&sql, limit)?))?;
        }
        ArchiveAction::Stats { db } => print(&Archive::open_read_only(&db)?.stats()?)?,
        ArchiveAction::Renames { db } => {
            print(&Value::Array(Archive::open_read_only(&db)?.renames()?))?
        }
    }
    Ok(())
}

#[cfg(not(feature = "archive"))]
pub async fn archive(_: &GlobalArgs, _: ArchiveAction) -> anyhow::Result<()> {
    anyhow::bail!("built without the `archive` feature")
}

// ── portfolio & watch ───────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct PortfolioArgs {
    /// Holdings file: lines `CODE QUANTITY [COST]` or JSON
    pub file: PathBuf,
    /// Daily drop (%) that raises an alert (weekly: twice this)
    #[arg(long, default_value_t = 5.0, value_parser = tr_f64)]
    pub drop: f64,
    /// Skip fund pages (no buy/sell state, faster)
    #[arg(long)]
    pub no_page: bool,
    #[arg(long, value_enum, default_value_t = OutputFormat::Humanize)]
    pub format: OutputFormat,
}

pub async fn portfolio(global: &GlobalArgs, a: PortfolioArgs) -> anyhow::Result<()> {
    let holdings = tefas::portfolio::parse_portfolio(&fs::read_to_string(&a.file)?)?;
    let (client, base) = client_for(global).await?;
    let v = tefas::portfolio::evaluate(&client, &base, &holdings, a.drop, !a.no_page).await?;
    out(global, a.format, &v, |v| {
        print_table(
            v["holdings"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
            &[
                ("KOD", "/code", 6),
                ("FON", "/name", 36),
                ("ADET", "/quantity", 12),
                ("FİYAT", "/price", 12),
                ("DEĞER", "/value", 14),
                ("1G%", "/change_1d", 7),
                ("1H%", "/change_1w", 7),
                ("K/Z", "/pnl", 12),
            ],
        );
        println!(
            "\nToplam: {} TL (günlük {}%)",
            cell(&v["total_value"]),
            cell(&v["change_1d"])
        );
        for al in v["alerts"].as_array().into_iter().flatten() {
            println!("⚠ {}: {}", cell(&al["code"]), cell(&al["alert"]));
        }
    })
}

#[derive(Args, Debug, Clone)]
pub struct WatchArgs {
    /// Registry file for change detection (created on first run)
    #[arg(long, default_value = "datasets/fund-registry.json")]
    pub state: PathBuf,
    /// Also check these holdings (file: `CODE QUANTITY [COST]` lines or JSON)
    #[arg(long)]
    pub portfolio: Option<PathBuf>,
    /// Only report changes for these fund codes (comma separated; default all)
    #[arg(long, value_delimiter = ',')]
    pub codes: Vec<String>,
    #[arg(long, default_value_t = 5.0, value_parser = tr_f64)]
    pub drop: f64,
    /// Send to Telegram (env TELEGRAM_BOT_TOKEN, TELEGRAM_CHAT_ID)
    #[arg(long)]
    pub telegram: bool,
    /// POST JSON {"text": ...} to this URL (Slack/Discord/Teams compatible)
    #[arg(long, env = "TEFAS_WEBHOOK_URL")]
    pub webhook: Option<String>,
    /// Open a GitHub issue (env GITHUB_TOKEN, GITHUB_REPOSITORY=owner/repo)
    #[arg(long)]
    pub github_issue: bool,
    /// Print the message without sending it
    #[arg(long)]
    pub dry_run: bool,
    /// Send even when nothing changed
    #[arg(long)]
    pub always: bool,
}

pub async fn watch(global: &GlobalArgs, a: WatchArgs) -> anyhow::Result<()> {
    let (client, base) = client_for(global).await?;
    let report = tefas::fundstatus::fund_changes(&client, &base, &a.state, true).await?;
    let filter: Vec<String> = a.codes.iter().map(|c| c.trim().to_uppercase()).collect();
    let mut lines = Vec::new();
    for c in &report.changes {
        if filter.is_empty() || filter.iter().any(|f| f == c.code()) {
            lines.push(format!("• {} — {}", c.code(), c.describe()));
        }
    }
    if let Some(p) = &a.portfolio {
        let holdings = tefas::portfolio::parse_portfolio(&fs::read_to_string(p)?)?;
        let v = tefas::portfolio::evaluate(&client, &base, &holdings, a.drop, true).await?;
        for al in v["alerts"].as_array().into_iter().flatten() {
            lines.push(format!("⚠ {} — {}", cell(&al["code"]), cell(&al["alert"])));
        }
    }
    let title = if report.baseline_created {
        format!(
            "TEFAS nöbetçisi: ilk kayıt oluşturuldu ({} fon)",
            report.fund_count
        )
    } else if lines.is_empty() {
        "TEFAS nöbetçisi: değişiklik yok".to_string()
    } else {
        format!("TEFAS nöbetçisi: {} uyarı", lines.len())
    };
    let text = if lines.is_empty() {
        title.clone()
    } else {
        format!("{title}\n\n{}", lines.join("\n"))
    };
    println!("{text}");
    let should_send = a.always || (!lines.is_empty() && !report.baseline_created);
    if a.dry_run || !should_send {
        return Ok(());
    }
    let mut errors = Vec::new();
    if a.telegram
        && let Err(e) = crate::notify::telegram(&text).await
    {
        errors.push(format!("telegram: {e:#}"));
    }
    if let Some(url) = &a.webhook
        && let Err(e) = crate::notify::webhook(url, &text).await
    {
        errors.push(format!("webhook: {e:#}"));
    }
    if a.github_issue
        && let Err(e) = crate::notify::github_issue(&title, &text).await
    {
        errors.push(format!("github: {e:#}"));
    }
    if !errors.is_empty() {
        anyhow::bail!("notification failed: {}", errors.join("; "));
    }
    Ok(())
}

// ── timeline & bulletin ─────────────────────────────────────────────────────

#[derive(Args, Debug, Clone)]
pub struct TimelineArgs {
    pub code: String,
    #[arg(long, default_value_t = 12)]
    pub months: u32,
    /// KAP disclosures as JSON (e.g. `python -m kapetl news CODE --days 365 --format json > kap.json`)
    #[arg(long)]
    pub kap: Option<PathBuf>,
    /// Command whose stdout is KAP disclosures JSON (run through the shell)
    #[arg(long)]
    pub kap_cmd: Option<String>,
    /// Take prices from this archive instead of TEFAS (longer history)
    #[arg(long)]
    pub db: Option<PathBuf>,
    #[arg(long, default_value = "timeline.html")]
    pub out: PathBuf,
}

pub(crate) fn load_kap(
    file: Option<&Path>,
    cmd: Option<&str>,
) -> anyhow::Result<Vec<tefas::report::KapEvent>> {
    let text = if let Some(f) = file {
        fs::read_to_string(f)?
    } else if let Some(c) = cmd {
        let output = if cfg!(windows) {
            std::process::Command::new("cmd").args(["/C", c]).output()?
        } else {
            std::process::Command::new("sh").args(["-c", c]).output()?
        };
        if !output.status.success() {
            anyhow::bail!(
                "--kap-cmd failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        return Ok(Vec::new());
    };
    // jsonl is accepted too.
    let v: Value = serde_json::from_str(&text).or_else(|_| {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(serde_json::from_str)
            .collect::<Result<Vec<Value>, _>>()
            .map(Value::Array)
    })?;
    Ok(tefas::report::parse_kap_events(&v))
}

pub async fn timeline(global: &GlobalArgs, a: TimelineArgs) -> anyhow::Result<()> {
    let events = load_kap(a.kap.as_deref(), a.kap_cmd.as_deref())?;
    let code = a.code.to_uppercase();
    let (client, base) = client_for(global).await?;
    let f = Fetcher::new(&client, &base);
    let mut prices = Vec::new();
    #[cfg(feature = "archive")]
    if let Some(db) = &a.db {
        prices = tefas::archive::Archive::open_read_only(db)?.price_series(&code, None)?;
    }
    if prices.is_empty() {
        prices = f.price_history(&code, a.months).await?;
    }
    let name =
        tefas::fundstatus::fund_status(&client, &base, std::slice::from_ref(&code), false, 1)
            .await
            .ok()
            .and_then(|r| {
                r.first()
                    .and_then(|x| x["name"].as_str().map(str::to_string))
            })
            .unwrap_or_default();
    let html = tefas::report::timeline_html(&code, &name, &prices, &events);
    if let Some(dir) = a.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    fs::write(&a.out, html)?;
    println!(
        "{} yazıldı: {} fiyat noktası, {} KAP bildirimi",
        a.out.display(),
        prices.len(),
        events.len()
    );
    Ok(())
}

#[derive(Args, Debug, Clone)]
pub struct BulletinArgs {
    /// Markdown output file (default: stdout)
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Also write the data as JSON here
    #[arg(long)]
    pub json: Option<PathBuf>,
    /// Registry for the closed/opened/renamed section
    #[arg(long)]
    pub registry: Option<PathBuf>,
    /// Do not overwrite the registry
    #[arg(long)]
    pub no_update: bool,
    /// KAP disclosures JSON (kap-cli) for the highlights section
    #[arg(long)]
    pub kap: Option<PathBuf>,
    #[arg(long)]
    pub kap_cmd: Option<String>,
    #[arg(long, default_value_t = 10)]
    pub top: usize,
}

pub async fn bulletin(global: &GlobalArgs, a: BulletinArgs) -> anyhow::Result<()> {
    let kap = load_kap(a.kap.as_deref(), a.kap_cmd.as_deref())?;
    let (client, base) = client_for(global).await?;
    let (data, md) = tefas::report::bulletin(
        &client,
        &base,
        a.registry.as_deref(),
        !a.no_update,
        &kap,
        a.top,
    )
    .await?;
    if let Some(j) = &a.json {
        fs::write(j, json_to_text(true, &data)?)?;
    }
    match &a.out {
        Some(p) => {
            if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                fs::create_dir_all(dir)?;
            }
            fs::write(p, &md)?;
            eprintln!("{} yazıldı", p.display());
        }
        None => print!("{md}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct T {
        #[command(flatten)]
        a: ScreenArgs,
    }

    #[test]
    fn screen_flags_override_sentence() {
        let t = T::parse_from([
            "t",
            "hisse",
            "fonları",
            "son",
            "1",
            "yılda",
            "%40",
            "üzeri",
            "--max-fee",
            "2,5",
            "--min-return",
            "3m:10",
            "--limit",
            "5",
            "--non-tefas",
        ]);
        let q = t.a.to_query().unwrap();
        assert_eq!(q.categories, vec!["hisse".to_string()]);
        assert_eq!(q.min_return, vec![(Period::Y1, 40.0), (Period::M3, 10.0)]);
        assert_eq!(q.max_fee, Some(2.5));
        assert_eq!(q.limit, Some(5));
        assert_eq!(q.tefas, Some(false));
        assert!(period_pct("10y:5").is_err());
    }

    #[test]
    fn table_cells() {
        assert_eq!(cell(&json!(1.23456)), "1.23");
        assert_eq!(cell(&json!(3)), "3");
        assert_eq!(cell(&Value::Null), "-");
        assert_eq!(truncate("abcdef", 4), "abc…");
    }
}
