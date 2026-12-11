//! Local SQLite archive ("zaman makinesi"): daily prices, sizes, investor
//! counts, portfolio allocations, fund names and platform status history.
//! TEFAS only shows recent data; the archive keeps what it no longer shows.

use std::fs;
use std::path::Path;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Weekday};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params, types::ValueRef};
use serde_json::{Map, Value, json};

use crate::analysis::{FUND_TYPES, Fetcher, PricePoint, allocation_of, closure_risk, num};
use crate::status::{FundRegistry, fetch_registry};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS funds(
  code TEXT PRIMARY KEY, name TEXT, fund_type TEXT, category TEXT, founder TEXT,
  first_seen TEXT, last_seen TEXT);
CREATE TABLE IF NOT EXISTS fund_names(
  code TEXT, name TEXT, first_seen TEXT, last_seen TEXT, PRIMARY KEY(code, name));
CREATE TABLE IF NOT EXISTS prices(
  code TEXT, date TEXT, price REAL, shares REAL, investors INTEGER, aum REAL,
  PRIMARY KEY(code, date));
CREATE TABLE IF NOT EXISTS allocations(
  code TEXT, date TEXT, asset TEXT, pct REAL, PRIMARY KEY(code, date, asset));
CREATE TABLE IF NOT EXISTS status_history(
  code TEXT, date TEXT, platform_status TEXT, on_tefas INTEGER, PRIMARY KEY(code, date));
CREATE TABLE IF NOT EXISTS runs(
  id INTEGER PRIMARY KEY, started TEXT, kind TEXT, detail TEXT);
CREATE INDEX IF NOT EXISTS prices_date ON prices(date);
CREATE VIEW IF NOT EXISTS v_latest_prices AS
  SELECT p.* FROM prices p
  JOIN (SELECT code, MAX(date) AS d FROM prices GROUP BY code) m
    ON p.code = m.code AND p.date = m.d;
CREATE VIEW IF NOT EXISTS v_latest_status AS
  SELECT s.* FROM status_history s
  JOIN (SELECT code, MAX(date) AS d FROM status_history GROUP BY code) m
    ON s.code = m.code AND s.date = m.d;
"#;

// Validate archive shape without scanning prices or treating legacy run data as proof.
const PRICE_ARCHIVE_PROBE: &str =
    "SELECT p.code, p.date, p.price, f.name, r.started, r.kind, r.detail
     FROM prices p, funds f, runs r LIMIT 0";

/// Tables written by [`Archive::export_csv`].
pub const TABLES: [&str; 5] = [
    "funds",
    "fund_names",
    "prices",
    "allocations",
    "status_history",
];

/// Local SQLite archive of fund data.
pub struct Archive {
    conn: Connection,
}

impl Archive {
    /// Open (or create) the archive at `path`.
    pub fn open(path: &Path) -> crate::Result<Self> {
        (|| -> anyhow::Result<Self> {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                fs::create_dir_all(dir)?;
            }
            let conn = Connection::open(path)?;
            conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
            conn.execute_batch(SCHEMA)?;
            Ok(Self { conn })
        })()
        .map_err(crate::Error::from)
    }

    /// Open an existing archive read-only (for queries from untrusted input).
    pub fn open_read_only(path: &Path) -> crate::Result<Self> {
        (|| -> anyhow::Result<Self> {
            let conn = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            Ok(Self { conn })
        })()
        .map_err(crate::Error::from)
    }

    /// In-memory archive (tests).
    pub fn in_memory() -> crate::Result<Self> {
        (|| -> anyhow::Result<Self> {
            let conn = Connection::open_in_memory()?;
            conn.execute_batch(SCHEMA)?;
            Ok(Self { conn })
        })()
        .map_err(crate::Error::from)
    }

    /// Store `fonGnlBlgSiraliGetirDosya` rows (one or many days).
    pub fn record_daily(&mut self, rows: &[Value], fund_type: &str) -> crate::Result<usize> {
        (|| -> anyhow::Result<usize> {
            let tx = self.conn.transaction()?;
            let mut n = 0;
            {
                let mut price = tx.prepare(
                    "INSERT INTO prices(code,date,price,shares,investors,aum) VALUES(?1,?2,?3,?4,?5,?6)
                     ON CONFLICT(code,date) DO UPDATE SET price=excluded.price, shares=excluded.shares,
                     investors=excluded.investors, aum=excluded.aum",
                )?;
                let mut fund = tx.prepare(
                    "INSERT INTO funds(code,name,fund_type,first_seen,last_seen) VALUES(?1,?2,?3,?4,?4)
                     ON CONFLICT(code) DO UPDATE SET
                       name = CASE WHEN excluded.last_seen >= funds.last_seen THEN excluded.name ELSE funds.name END,
                       fund_type = excluded.fund_type,
                       first_seen = MIN(funds.first_seen, excluded.first_seen),
                       last_seen = MAX(funds.last_seen, excluded.last_seen)",
                )?;
                let mut name = tx.prepare(
                    "INSERT INTO fund_names(code,name,first_seen,last_seen) VALUES(?1,?2,?3,?3)
                     ON CONFLICT(code,name) DO UPDATE SET
                       first_seen = MIN(fund_names.first_seen, excluded.first_seen),
                       last_seen = MAX(fund_names.last_seen, excluded.last_seen)",
                )?;
                for r in rows {
                    let (Some(code), Some(date)) = (
                        r.get("fonKodu").and_then(Value::as_str),
                        r.get("tarih").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    let date: String = date.chars().take(10).collect();
                    let title = r
                        .get("fonUnvan")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .trim();
                    price.execute(params![
                        code,
                        date,
                        r.get("fiyat").and_then(num).filter(|p| *p > 0.0),
                        r.get("tedPaySayisi").and_then(num),
                        r.get("kisiSayisi").and_then(num).map(crate::parser::trunc_i64),
                        r.get("portfoyBuyukluk").and_then(num),
                    ])?;
                    fund.execute(params![code, title, fund_type, date])?;
                    if !title.is_empty() {
                        name.execute(params![code, title, date])?;
                    }
                    n += 1;
                }
            }
            tx.commit()?;
            Ok(n)
            })()
        .map_err(crate::Error::from)
    }

    /// Commit a validated batch of price cells and count only inserted or changed cells.
    /// Existing size, shares, investor and fund metadata are left untouched.
    pub fn commit_price_cells(
        &mut self,
        rows: &[(String, NaiveDate, f64)],
    ) -> crate::Result<usize> {
        self.commit_price_batch(rows, false)
    }

    /// Commit the final price batch and mark the canonical scoped run complete.
    /// The price update and completion marker succeed or roll back together.
    pub fn complete_price_ingest(
        &mut self,
        rows: &[(String, NaiveDate, f64)],
    ) -> crate::Result<usize> {
        self.commit_price_batch(rows, true)
    }

    /// Mark an empty completed run on an existing archive without creating or
    /// initializing a newly appearing file.
    pub fn complete_existing_price_ingest(path: &Path) -> crate::Result<usize> {
        (|| -> anyhow::Result<usize> {
            let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            let mut archive = Self { conn };
            Ok(archive.complete_price_ingest(&[])?)
        })()
        .map_err(crate::Error::from)
    }

    fn commit_price_batch(
        &mut self,
        rows: &[(String, NaiveDate, f64)],
        completed: bool,
    ) -> crate::Result<usize> {
        (|| -> anyhow::Result<usize> {
            let tx = self.conn.transaction()?;
            let mut changed = 0;
            {
                let mut st = tx.prepare(
                    "INSERT INTO prices(code,date,price) VALUES(?1,?2,?3)
                     ON CONFLICT(code,date) DO UPDATE SET price=excluded.price
                     WHERE prices.price IS NOT excluded.price",
                )?;
                for (code, date, price) in rows {
                    anyhow::ensure!(price.is_finite() && *price > 0.0, "invalid price");
                    changed += st.execute(params![code, date.to_string(), price])?;
                }
            }
            if completed {
                // Probe shape in the very same transaction before writing evidence.
                // The zero-row projection reads no observations or legacy metadata.
                tx.prepare(PRICE_ARCHIVE_PROBE)?;
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS local_ingestion_last_run (
                       dataset TEXT PRIMARY KEY NOT NULL,
                       outcome TEXT NOT NULL CHECK (outcome IN ('current', 'updated')),
                       at_utc TEXT NOT NULL
                     );",
                )?;
                tx.execute(
                    "INSERT INTO local_ingestion_last_run(dataset,outcome,at_utc)
                     VALUES('prices','updated',strftime('%Y-%m-%dT%H:%M:%SZ','now'))
                     ON CONFLICT(dataset) DO UPDATE SET
                       outcome=excluded.outcome, at_utc=excluded.at_utc",
                    [],
                )?;
            }
            tx.commit()?;
            Ok(changed)
        })()
        .map_err(crate::Error::from)
    }

    /// Return only the latest committed canonical price completion, never legacy runs.
    /// An absent metadata table or price row is not an archive error.
    pub fn price_ingest_last_run(&self) -> crate::Result<Option<Value>> {
        (|| -> anyhow::Result<Option<Value>> {
            let tx = self.conn.unchecked_transaction()?;
            // Execute the zero-row projection to start the read snapshot before
            // checking for the optional proof table.
            tx.query_row(PRICE_ARCHIVE_PROBE, [], |_| Ok(())).optional()?;
            let kind = tx.query_row(
                    "SELECT type FROM sqlite_schema WHERE name='local_ingestion_last_run'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let Some(kind) = kind else { return Ok(None) };
            anyhow::ensure!(kind == "table", "invalid ingestion metadata");
            let mut statement = tx.prepare(
                "SELECT outcome,at_utc FROM local_ingestion_last_run WHERE dataset='prices' LIMIT 2",
            )?;
            let mut rows = statement.query([])?;
            let Some(row) = rows.next()? else { return Ok(None) };
            let (outcome, at_utc): (String, String) = (row.get(0)?, row.get(1)?);
            anyhow::ensure!(rows.next()?.is_none(), "duplicate ingestion metadata");
            let instant = DateTime::parse_from_rfc3339(&at_utc)?;
            anyhow::ensure!(
                matches!(outcome.as_str(), "current" | "updated")
                    && instant.to_utc().format("%Y-%m-%dT%H:%M:%SZ").to_string() == at_utc,
                "invalid ingestion metadata"
            );
            Ok(Some(json!({"outcome":outcome,"at_utc":at_utc})))
        })()
        .map_err(crate::Error::from)
    }

    /// Store `dagilimSiraliGetirDosya` rows.
    pub fn record_allocations(&mut self, rows: &[Value]) -> crate::Result<usize> {
        (|| -> anyhow::Result<usize> {
            let tx = self.conn.transaction()?;
            let mut n = 0;
            {
                let mut st = tx.prepare(
                    "INSERT OR REPLACE INTO allocations(code,date,asset,pct) VALUES(?1,?2,?3,?4)",
                )?;
                for r in rows {
                    let (Some(code), Some(date)) = (
                        r.get("fonKodu").and_then(Value::as_str),
                        r.get("tarih").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    let date: String = date.chars().take(10).collect();
                    for (asset, pct) in allocation_of(r) {
                        st.execute(params![code, date, asset, pct])?;
                        n += 1;
                    }
                }
            }
            tx.commit()?;
            Ok(n)
        })()
        .map_err(crate::Error::from)
    }

    /// Store category/founder and a status row for funds whose platform
    /// status or TEFAS flag changed since the last recorded one.
    /// `date` is the observation day, not the effective date of any status.
    pub fn record_registry(&mut self, reg: &FundRegistry, date: &str) -> crate::Result<usize> {
        (|| -> anyhow::Result<usize> {
            let tx = self.conn.transaction()?;
            let mut changed = 0;
            {
                let mut meta = tx.prepare(
                    "INSERT INTO funds(code,name,fund_type,category,founder,first_seen,last_seen)
                     VALUES(?1,?2,NULL,?3,?4,?5,?5)
                     ON CONFLICT(code) DO UPDATE SET
                       category = COALESCE(excluded.category, funds.category),
                       founder = COALESCE(excluded.founder, funds.founder),
                       last_seen = MAX(funds.last_seen, excluded.last_seen)",
                )?;
                let mut last = tx.prepare(
                    "SELECT platform_status, on_tefas FROM status_history WHERE code=?1
                     ORDER BY date DESC LIMIT 1",
                )?;
                let mut ins = tx.prepare(
                    "INSERT OR REPLACE INTO status_history(code,date,platform_status,on_tefas)
                     VALUES(?1,?2,?3,?4)",
                )?;
                for (code, f) in &reg.funds {
                    meta.execute(params![code, f.name, f.fund_type, f.founder, date])?;
                    let status = f.platform_status.map(|s| s.as_str().to_string());
                    let tefas = f.on_tefas.map(i64::from);
                    let prev: Option<(Option<String>, Option<i64>)> = last
                        .query_row(params![code], |r| Ok((r.get(0)?, r.get(1)?)))
                        .ok();
                    if prev.as_ref() != Some(&(status.clone(), tefas)) {
                        ins.execute(params![code, date, status, tefas])?;
                        changed += 1;
                    }
                }
            }
            tx.commit()?;
            Ok(changed)
        })()
        .map_err(crate::Error::from)
    }

    fn record_observed_registry(
        &mut self,
        reg: &FundRegistry,
    ) -> anyhow::Result<(NaiveDate, usize)> {
        let date = DateTime::parse_from_rfc3339(&reg.captured_at)?
            .naive_utc()
            .date();
        let changes = self.record_registry(reg, &date.to_string())?;
        Ok((date, changes))
    }

    fn log_run(&self, kind: &str, detail: &Value) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT INTO runs(started,kind,detail) VALUES(datetime('now'),?1,?2)",
            params![kind, detail.to_string()],
        )?;
        Ok(())
    }

    /// Run a read-only SQL statement and return the rows as JSON objects.
    pub fn query_json(&self, sql: &str, max_rows: usize) -> crate::Result<Vec<Value>> {
        (|| -> anyhow::Result<Vec<Value>> {
            let mut st = self.conn.prepare(sql)?;
            if !st.readonly() {
                anyhow::bail!("only read-only statements (SELECT/WITH) are allowed");
            }
            let cols: Vec<String> = st.column_names().map(|c| c.to_string()).collect();
            let mut rows = st.query([])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let mut obj = Map::new();
                for (i, c) in cols.iter().enumerate() {
                    let v = match r.get_ref(i)? {
                        ValueRef::Null => Value::Null,
                        ValueRef::Integer(x) => json!(x),
                        ValueRef::Real(x) => json!(x),
                        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                        ValueRef::Blob(b) => json!(format!("<{} bytes>", b.len())),
                    };
                    obj.insert(c.clone(), v);
                }
                out.push(Value::Object(obj));
                if out.len() >= max_rows {
                    break;
                }
            }
            Ok(out)
        })()
        .map_err(crate::Error::from)
    }

    /// Read at most 1,000 daily prices between two inclusive archive dates.
    /// Returns `None` when the result exceeds the limit; no rows are silently dropped.
    pub fn bounded_price_series(
        &self,
        code: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> crate::Result<Option<Vec<PricePoint>>> {
        (|| -> anyhow::Result<Option<Vec<PricePoint>>> {
            let mut stmt = self.conn.prepare(
                "SELECT date, price FROM prices
                 WHERE code = ?1 AND date BETWEEN ?2 AND ?3 AND price IS NOT NULL
                 ORDER BY date LIMIT 1001",
            )?;
            let rows = stmt
                .query_map(params![code, from.to_string(), to.to_string()], |row| {
                    Ok(PricePoint {
                        date: row.get(0)?,
                        price: row.get(1)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((rows.len() <= 1000).then_some(rows))
        })()
        .map_err(crate::Error::from)
    }

    /// Price series of `code` from the archive (dates `YYYY-MM-DD`).
    pub fn price_series(&self, code: &str, from: Option<&str>) -> crate::Result<Vec<PricePoint>> {
        (|| -> anyhow::Result<Vec<PricePoint>> {
            let mut st = self.conn.prepare(
                "SELECT date, price FROM prices WHERE code=?1 AND date>=?2 AND price IS NOT NULL ORDER BY date",
            )?;
            let it = st.query_map(params![code.to_uppercase(), from.unwrap_or("0000")], |r| {
                Ok(PricePoint {
                    date: r.get(0)?,
                    price: r.get(1)?,
                })
            })?;
            Ok(it.collect::<Result<_, _>>()?)
            })()
        .map_err(crate::Error::from)
    }

    /// Row counts and covered date range.
    pub fn stats(&self) -> crate::Result<Value> {
        (|| -> anyhow::Result<Value> {
            let count = |t: &str| -> anyhow::Result<i64> {
                Ok(self
                    .conn
                    .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))?)
            };
            let (first, last, days): (Option<String>, Option<String>, i64) = self.conn.query_row(
                "SELECT MIN(date), MAX(date), COUNT(DISTINCT date) FROM prices",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let last_run: Option<String> = self
                .conn
                .query_row("SELECT MAX(started) FROM runs", [], |r| r.get(0))
                .ok()
                .flatten();
            Ok(json!({
                "funds": count("funds")?,
                "prices": count("prices")?,
                "allocations": count("allocations")?,
                "status_rows": count("status_history")?,
                "name_rows": count("fund_names")?,
                "first_date": first,
                "last_date": last,
                "days": days,
                "last_run": last_run,
            }))
        })()
        .map_err(crate::Error::from)
    }

    /// Funds with more than one recorded name (renames).
    pub fn renames(&self) -> crate::Result<Vec<Value>> {
        (|| -> anyhow::Result<Vec<Value>> {
            Ok(self.query_json(
                "SELECT code, name, first_seen, last_seen FROM fund_names
                 WHERE code IN (SELECT code FROM fund_names GROUP BY code HAVING COUNT(*) > 1)
                 ORDER BY code, first_seen",
                100_000,
            )?)
        })()
        .map_err(crate::Error::from)
    }

    /// Closure-risk score per active fund over the last `days` days.
    pub fn closure_risks(&self, days: i64, top: usize) -> crate::Result<Vec<Value>> {
        (|| -> anyhow::Result<Vec<Value>> {
            let since = (Local::now().date_naive() - Duration::days(days))
                .format("%Y-%m-%d")
                .to_string();
            let mut st = self.conn.prepare(
                "WITH w AS (SELECT * FROM prices WHERE date >= ?1 AND aum IS NOT NULL),
                      f AS (SELECT code, MIN(date) d0, MAX(date) d1 FROM w GROUP BY code)
                 SELECT f.code, fu.name, a.aum, a.investors, b.aum, b.investors, f.d0, f.d1
                 FROM f JOIN w a ON a.code=f.code AND a.date=f.d0
                        JOIN w b ON b.code=f.code AND b.date=f.d1
                        LEFT JOIN funds fu ON fu.code=f.code
                        LEFT JOIN v_latest_status s ON s.code=f.code
                 WHERE f.d0 < f.d1 AND COALESCE(s.platform_status,'aktif')='aktif'",
            )?;
            let mut out: Vec<Value> = st
                .query_map(params![since], |r| {
                    let a: (f64, f64) = (
                        r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                        r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                    );
                    let b: (f64, f64) = (
                        r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                        r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    );
                    Ok(json!({
                        "code": r.get::<_, String>(0)?,
                        "name": r.get::<_, Option<String>>(1)?,
                        "risk": closure_risk(a, b),
                        "aum_from": a.0, "aum_to": b.0,
                        "investors_from": a.1, "investors_to": b.1,
                        "from": r.get::<_, String>(6)?, "to": r.get::<_, String>(7)?,
                    }))
                })?
                .collect::<Result<_, _>>()?;
            out.sort_by(|a, b| {
                b["risk"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .total_cmp(&a["risk"].as_f64().unwrap_or(0.0))
            });
            out.truncate(top);
            Ok(out)
        })()
        .map_err(crate::Error::from)
    }

    /// Write each table as `<dir>/<table>.csv` (UTF-8, header row).
    pub fn export_csv(&self, dir: &Path) -> crate::Result<Vec<(String, usize)>> {
        (|| -> anyhow::Result<Vec<(String, usize)>> {
            fs::create_dir_all(dir)?;
            let mut written = Vec::new();
            for t in TABLES {
                let mut st = self.conn.prepare(&format!("SELECT * FROM {t}"))?;
                let cols: Vec<String> = st.column_names().map(|c| c.to_string()).collect();
                let mut out = String::new();
                out.push_str(&cols.join(","));
                out.push('\n');
                let mut rows = st.query([])?;
                let mut n = 0;
                while let Some(r) = rows.next()? {
                    let cells: Vec<String> = (0..cols.len())
                        .map(|i| match r.get_ref(i) {
                            Ok(ValueRef::Integer(x)) => x.to_string(),
                            Ok(ValueRef::Real(x)) => x.to_string(),
                            Ok(ValueRef::Text(t)) => csv_cell(&String::from_utf8_lossy(t)),
                            _ => String::new(),
                        })
                        .collect();
                    out.push_str(&cells.join(","));
                    out.push('\n');
                    n += 1;
                }
                fs::write(dir.join(format!("{t}.csv")), out)?;
                written.push((t.to_string(), n));
            }
            Ok(written)
        })()
        .map_err(crate::Error::from)
    }
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn yyyymmdd(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

/// Last weekday strictly before `today`.
pub fn last_business_day(today: NaiveDate) -> NaiveDate {
    let mut d = today - Duration::days(1);
    while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
        d -= Duration::days(1);
    }
    d
}

/// Daily capture: prices/sizes for every fund family, allocations and the
/// fund registry (status, category, founder). `date` is `YYYYMMDD` and
/// applies only to market data. The registry is recorded on its UTC capture day.
pub async fn update(
    f: &Fetcher<'_>,
    archive: &mut Archive,
    date: Option<&str>,
) -> crate::Result<Value> {
    let result: anyhow::Result<Value> = async {
        let day = date
            .map(str::to_string)
            .unwrap_or_else(|| yyyymmdd(last_business_day(Local::now().date_naive())));
        let mut prices = 0;
        let mut allocs = 0;
        let mut errors = Vec::new();
        for ty in FUND_TYPES {
            match f.daily(ty, Some(&day), None).await {
                Ok(rows) => prices += archive.record_daily(&rows, ty)?,
                Err(e) => errors.push(format!("daily {ty}: {e:#}")),
            }
            match f.allocations(ty, Some(&day)).await {
                Ok(rows) => allocs += archive.record_allocations(&rows)?,
                Err(e) => errors.push(format!("allocations {ty}: {e:#}")),
            }
        }
        let (registry_observed_date, status_changes) =
            match fetch_registry(f.client(), f.base_url()).await {
                Ok(reg) => {
                    let (observed_date, changes) = archive.record_observed_registry(&reg)?;
                    (Some(observed_date.to_string()), changes)
                }
                Err(e) => {
                    errors.push(format!("registry: {e:#}"));
                    (None, 0)
                }
            };
        let report = json!({
            "date": day,
            "price_rows": prices,
            "allocation_rows": allocs,
            "status_changes": status_changes,
            "registry_observed_date": registry_observed_date,
            "errors": errors,
        });
        archive.log_run("update", &report)?;
        Ok(report)
    }
    .await;
    result.map_err(crate::Error::from)
}

/// Load daily prices for `from..=to` (`YYYYMMDD`) in two-week requests.
pub async fn backfill(
    f: &Fetcher<'_>,
    archive: &mut Archive,
    from: &str,
    to: &str,
    mut progress: impl FnMut(&str),
) -> crate::Result<Value> {
    let result: anyhow::Result<Value> = async {
        let parse = |s: &str| NaiveDate::parse_from_str(s, "%Y%m%d");
        let (mut start, end) = (parse(from)?, parse(to)?);
        let mut total = 0;
        let mut errors = Vec::new();
        while start <= end {
            let stop = (start + Duration::days(13)).min(end);
            let (a, b) = (yyyymmdd(start), yyyymmdd(stop));
            progress(&format!("{a}..{b}"));
            for ty in FUND_TYPES {
                match f.daily(ty, Some(&a), Some(&b)).await {
                    Ok(rows) => total += archive.record_daily(&rows, ty)?,
                    Err(e) => errors.push(format!("{ty} {a}..{b}: {e:#}")),
                }
            }
            start = stop + Duration::days(1);
        }
        let report = json!({"from": from, "to": to, "price_rows": total, "errors": errors});
        archive.log_run("backfill", &report)?;
        Ok(report)
    }
    .await;
    result.map_err(crate::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{FundEntry, PlatformStatus};
    use std::collections::BTreeMap;

    #[test]
    fn records_prices_names_status_and_exports() {
        let mut a = Archive::in_memory().unwrap();
        let rows = vec![
            json!({"fonKodu":"AAA","fonUnvan":"OLD NAME","tarih":"2026-11-02","fiyat":1.0,"tedPaySayisi":10,"kisiSayisi":100,"portfoyBuyukluk":50_000_000.0}),
            json!({"fonKodu":"AAA","fonUnvan":"NEW NAME","tarih":"2026-12-02","fiyat":1.1,"tedPaySayisi":10,"kisiSayisi":40,"portfoyBuyukluk":5_000_000.0}),
        ];
        assert_eq!(a.record_daily(&rows, "YAT").unwrap(), 2);
        assert_eq!(a.record_daily(&rows, "YAT").unwrap(), 2); // idempotent
        assert_eq!(a.price_series("aaa", None).unwrap().len(), 2);
        assert_eq!(a.renames().unwrap().len(), 2);
        let name: String = a
            .conn
            .query_row("SELECT name FROM funds WHERE code='AAA'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "NEW NAME");

        let alloc =
            vec![json!({"fonKodu":"AAA","tarih":"2026-12-02","hs":80.0,"tpp":20.0,"dt":null})];
        assert_eq!(a.record_allocations(&alloc).unwrap(), 2);

        let mut funds = BTreeMap::new();
        funds.insert(
            "AAA".to_string(),
            FundEntry {
                name: "NEW NAME".into(),
                fund_type: Some("YAT".into()),
                founder: Some("XYZ".into()),
                on_tefas: Some(true),
                platform_status: Some(PlatformStatus::Active),
                since: None,
            },
        );
        let mut reg = FundRegistry {
            captured_at: "x".into(),
            funds,
        };
        assert_eq!(a.record_registry(&reg, "2026-12-02").unwrap(), 1);
        assert_eq!(a.record_registry(&reg, "2026-12-03").unwrap(), 0);
        reg.funds.get_mut("AAA").unwrap().platform_status = Some(PlatformStatus::Closed);
        assert_eq!(a.record_registry(&reg, "2026-12-04").unwrap(), 1);

        assert!(a.query_json("DELETE FROM prices", 10).is_err());
        let r = a
            .query_json("SELECT COUNT(*) AS n FROM prices", 10)
            .unwrap();
        assert_eq!(r[0]["n"], json!(2));
        assert_eq!(a.stats().unwrap()["days"], json!(2));

        let dir = std::env::temp_dir().join(format!("tefas-archive-test-{}", std::process::id()));
        let written = a.export_csv(&dir).unwrap();
        assert!(written.iter().any(|(t, n)| t == "prices" && *n == 2));
        let csv = fs::read_to_string(dir.join("funds.csv")).unwrap();
        assert!(csv.starts_with("code,name,"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn registry_day_is_observed_separately_from_market_and_effective_dates() {
        let mut a = Archive::in_memory().unwrap();
        a.record_daily(
            &[json!({"fonKodu":"AAA","fonUnvan":"FUND","tarih":"2026-11-02","fiyat":1.25})],
            "YAT",
        )
        .unwrap();
        let mut reg = FundRegistry {
            captured_at: "2026-12-07T00:30:00+03:00".into(),
            funds: BTreeMap::from([(
                "AAA".into(),
                FundEntry {
                    name: "FUND".into(),
                    fund_type: Some("YAT".into()),
                    founder: Some("FOUNDER".into()),
                    on_tefas: Some(true),
                    platform_status: Some(PlatformStatus::Closed),
                    since: Some("2026-11-13".into()),
                },
            )]),
        };
        let (date, count) = a.record_observed_registry(&reg).unwrap();
        assert_eq!(date.to_string(), "2026-12-06");
        assert_eq!(count, 1);
        assert_eq!(a.record_observed_registry(&reg).unwrap().1, 0);
        assert_eq!(
            a.query_json("SELECT code, date FROM status_history", 10)
                .unwrap(),
            [json!({"code":"AAA","date":"2026-12-06"})]
        );
        assert_eq!(
            a.query_json("SELECT date, price FROM prices", 10).unwrap(),
            [json!({"date":"2026-11-02","price":1.25})]
        );

        reg.captured_at = "invalid".into();
        reg.funds.get_mut("AAA").unwrap().platform_status = Some(PlatformStatus::Active);
        assert!(a.record_observed_registry(&reg).is_err());
        assert_eq!(
            a.query_json("SELECT platform_status FROM v_latest_status", 10)
                .unwrap(),
            [json!({"platform_status":PlatformStatus::Closed.as_str()})]
        );
    }

    #[test]
    fn bounded_prices_are_inclusive_ordered_and_never_truncated() {
        let mut archive = Archive::in_memory().unwrap();
        let first = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
        archive
            .record_daily(
                &(0..1001)
                    .rev()
                    .map(|i| json!({"fonKodu":"AAA","tarih":(first + Duration::days(i)).to_string(),"fiyat":i + 1}))
                    .collect::<Vec<_>>(),
                "YAT",
            )
            .unwrap();
        let last = first + Duration::days(999);
        let rows = archive
            .bounded_price_series("AAA", first, last)
            .unwrap()
            .unwrap();
        assert_eq!(rows.len(), 1000);
        assert_eq!(rows[0].date, first.to_string());
        assert_eq!(rows[999].date, last.to_string());
        assert!(
            archive
                .bounded_price_series("INVALID", first, last)
                .unwrap()
                .unwrap()
                .is_empty()
        );
        assert!(
            archive
                .bounded_price_series("AAA", first, last + Duration::days(1))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn price_commit_counts_real_changes_and_rolls_back_a_faulty_batch() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let mut archive = Archive::in_memory().unwrap();
        archive
            .record_daily(
                &[json!({"fonKodu":"AAA","tarih":"2026-06-01","fiyat":1,"tedPaySayisi":50})],
                "YAT",
            )
            .unwrap();
        assert_eq!(
            archive
                .commit_price_cells(&[("AAA".into(), day, 1.0)])
                .unwrap(),
            0
        );
        assert!(
            archive
                .commit_price_cells(&[("AAA".into(), day, 2.0), ("BBB".into(), day, f64::INFINITY)])
                .is_err()
        );
        assert_eq!(
            archive
                .query_json("SELECT price, shares FROM prices", 10)
                .unwrap(),
            [json!({"price":1.0,"shares":50.0})]
        );
        assert_eq!(
            archive
                .commit_price_cells(&[("AAA".into(), day, 2.0), ("BBB".into(), day, 1.0)])
                .unwrap(),
            2
        );
        assert_eq!(
            archive
                .query_json("SELECT price, shares FROM prices ORDER BY code", 10)
                .unwrap(),
            [
                json!({"price":2.0,"shares":50.0}),
                json!({"price":1.0,"shares":null})
            ]
        );
    }

    #[test]
    fn canonical_price_completion_is_atomic_and_does_not_use_legacy_runs() {
        let mut a = Archive::in_memory().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        a.log_run("update", &json!({"errors":[]})).unwrap();
        assert!(a.price_ingest_last_run().unwrap().is_none());

        assert_eq!(a.complete_price_ingest(&[]).unwrap(), 0);
        a.conn.execute(
            "UPDATE local_ingestion_last_run SET outcome='current', at_utc='2026-01-01T00:00:00Z'",
            [],
        ).unwrap();
        let previous = json!({"outcome":"current","at_utc":"2026-01-01T00:00:00Z"});
        a.commit_price_cells(&[("PRIOR".into(), day, 1.0)]).unwrap();
        a.conn
            .execute_batch(
                "CREATE TRIGGER injected_failure BEFORE UPDATE ON local_ingestion_last_run
             BEGIN SELECT RAISE(ABORT,'synthetic metadata failure'); END;",
            )
            .unwrap();
        assert!(
            a.complete_price_ingest(&[("FINAL".into(), day, 2.0)])
                .is_err()
        );
        assert_eq!(
            a.query_json("SELECT code FROM prices", 10).unwrap(),
            [json!({"code":"PRIOR"})]
        );
        assert_eq!(a.price_ingest_last_run().unwrap(), Some(previous));

        a.conn
            .execute_batch("DROP TRIGGER injected_failure;")
            .unwrap();
        assert_eq!(a.complete_price_ingest(&[]).unwrap(), 0);
        assert_eq!(
            a.price_ingest_last_run().unwrap().unwrap()["outcome"],
            "updated"
        );
        a.conn
            .execute(
                "UPDATE local_ingestion_last_run SET at_utc='2026-01-01T03:00:00+03:00'",
                [],
            )
            .unwrap();
        assert!(a.price_ingest_last_run().is_err());
    }

    #[test]
    fn csv_quoting_and_business_days() {
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("x\"y"), "\"x\"\"y\"");
        let mon = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        assert_eq!(
            last_business_day(mon),
            NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
        );
    }
}
