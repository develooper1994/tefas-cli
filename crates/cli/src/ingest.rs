//! Explicit archive price collection. No read path calls this module.

use std::{
    collections::BTreeMap,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use chrono::{Duration, FixedOffset, NaiveDate, Utc};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use tefas::{
    NetworkClient, Operation,
    analysis::{FUND_TYPES, Fetcher, num},
    archive::{Archive, last_business_day},
    snapshot::{EndpointStatus, classify},
};

use crate::{GlobalArgs, build_app_config, json_to_text};

#[derive(Debug, Clone, Args)]
pub(crate) struct Options {
    /// Archive destination (default: TEFAS_DB or tefas.sqlite)
    #[arg(long, default_value = "tefas.sqlite", env = "TEFAS_DB")]
    db: PathBuf,
    /// Receipt format (JSON only)
    #[arg(long, value_parser = ["json"], default_value = "json")]
    format: String,
}

#[derive(Debug, Clone, Subcommand)]
pub(crate) enum Update {
    /// Collect prices for the last weekday (not a market-holiday check)
    Prices {
        #[command(flatten)]
        options: Options,
    },
}

#[derive(Debug, Clone, Subcommand)]
pub(crate) enum Backfill {
    /// Collect prices for an inclusive ISO market date range
    Prices {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[command(flatten)]
        options: Options,
    },
}

fn parse_date(text: &str) -> anyhow::Result<NaiveDate> {
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_err(|_| anyhow::anyhow!("invalid_query: expected YYYY-MM-DD dates"))?;
    anyhow::ensure!(
        text.len() == 10 && text == date.to_string() && !text.starts_with("0000"),
        "invalid_query: expected YYYY-MM-DD dates"
    );
    Ok(date)
}

fn check_destination(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(info) if info.is_file() => Archive::open_read_only(path)
            .and_then(|a| {
                a.query_json(
                    "SELECT p.code, p.date, p.price, f.name, r.started, r.kind, r.detail
                     FROM prices p, funds f, runs r LIMIT 0",
                    1,
                )
            })
            .is_ok(),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            // An existing non-directory ancestor means no archive can be created.
            // Do not create directories before validation and collection.
            path.ancestors()
                .skip(1)
                .filter(|p| !p.as_os_str().is_empty())
                .find_map(|p| match std::fs::metadata(p) {
                    Ok(info) => Some(info.is_dir()),
                    Err(e) if e.kind() == ErrorKind::NotFound => None,
                    Err(_) => Some(false),
                })
                .unwrap_or(true)
        }
        _ => false,
    }
}

type Cells = Vec<(String, NaiveDate, f64)>;

fn validate(value: Value, from: NaiveDate, to: NaiveDate) -> Option<Cells> {
    if matches!(classify(&value).0, EndpointStatus::Error)
        || value.get("errorCode").is_some_and(|code| !code.is_null())
    {
        return None;
    }
    // Match the saved TEFAS response contract; a missing list is not a valid empty list.
    let mut cells = BTreeMap::new();
    for row in value.get("resultList")?.as_array()? {
        let code = row.get("fonKodu")?.as_str()?;
        if !(1..=16).contains(&code.len())
            || !code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        let date = parse_date(row.get("tarih")?.as_str()?).ok()?;
        let price = num(row.get("fiyat")?).filter(|p| p.is_finite() && *p > 0.0)?;
        if !(from..=to).contains(&date)
            || cells
                .insert((code.to_ascii_uppercase(), date), price)
                // Exact match on purpose: the same row parsed twice gives the
                // same bits; any difference is a conflicting duplicate.
                .is_some_and(|old| old.to_bits() != price.to_bits())
        {
            return None;
        }
    }
    Some(
        cells
            .into_iter()
            .map(|((code, date), price)| (code, date, price))
            .collect(),
    )
}

fn receipt(
    global: &GlobalArgs,
    from: NaiveDate,
    to: NaiveDate,
    outcome: &str,
    changed: usize,
) -> anyhow::Result<()> {
    println!(
        "{}",
        json_to_text(
            global.pretty,
            &json!({
                "dataset": "prices",
                "requested_range": {"from": from.to_string(), "to": to.to_string()},
                "outcome": outcome,
                "changed_rows": changed,
                "newly_covered_days": null,
            })
        )?
    );
    if matches!(outcome, "partial" | "failed") {
        // Preserve the embeddable CLI entry point: return failure rather than
        // terminating its caller, and do not expose upstream error bodies.
        anyhow::bail!("price ingestion {outcome}");
    }
    Ok(())
}

async fn collect(
    global: &GlobalArgs,
    db: &Path,
    from: NaiveDate,
    to: NaiveDate,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        check_destination(db),
        "archive_error: cannot use the specified TEFAS archive destination"
    );
    let cfg = build_app_config(global, false);
    let client = NetworkClient::new(&cfg)
        .map_err(|_| anyhow::anyhow!("invalid_query: invalid TEFAS network configuration"))?;
    let fetcher = Fetcher::new(&client, &cfg.base_url);
    let mut archive = None;
    let mut good = 0;
    let mut failed = 0;
    let mut changed = 0;
    let mut start = from;
    'windows: loop {
        let mut seen = BTreeMap::new();
        let stop = start
            .checked_add_signed(Duration::days(13))
            .unwrap_or(to)
            .min(to);
        for (index, family) in FUND_TYPES.into_iter().enumerate() {
            let payload = json!({
                "fonTipi": family, "basTarih": start.format("%Y%m%d").to_string(),
                "bitTarih": stop.format("%Y%m%d").to_string(),
            });
            let rows = fetcher
                .op(Operation::FonGnlBlgSiraliGetirDosya, payload)
                .await
                .ok()
                .and_then(|value| validate(value, start, stop));
            let Some(mut rows) = rows else {
                failed += 1;
                continue;
            };
            if rows.iter().any(|(code, date, price)| {
                seen.get(&(code.clone(), *date))
                    .is_some_and(|last: &f64| last.to_bits() != price.to_bits())
            }) {
                failed += 1;
                continue;
            }
            rows.retain(|(code, date, _)| !seen.contains_key(&(code.clone(), *date)));
            let complete = stop == to && index + 1 == FUND_TYPES.len() && failed == 0;
            if rows.is_empty() && (!complete || (archive.is_none() && !db.exists())) {
                good += 1;
                continue;
            }
            let committed = if rows.is_empty() && archive.is_none() {
                Archive::complete_existing_price_ingest(db).ok()
            } else {
                if archive.is_none() {
                    archive = Archive::open(db).ok();
                }
                archive.as_mut().and_then(|a| {
                    if complete {
                        a.complete_price_ingest(&rows).ok()
                    } else {
                        a.commit_price_cells(&rows).ok()
                    }
                })
            };
            match committed {
                Some(count) => {
                    good += 1;
                    changed += count;
                    seen.extend(
                        rows.into_iter()
                            .map(|(code, date, price)| ((code, date), price)),
                    );
                }
                None => {
                    failed += 1;
                    break 'windows;
                }
            }
        }
        if stop == to {
            break;
        }
        start = stop
            .succ_opt()
            .expect("window end before validated range end");
    }
    let outcome = match (good, failed) {
        (0, _) => "failed",
        (_, 0) => "updated",
        _ => "partial",
    };
    receipt(global, from, to, outcome, changed)
}

pub async fn update(global: &GlobalArgs, dataset: Update) -> anyhow::Result<()> {
    let Update::Prices { options } = dataset;
    let market_offset = FixedOffset::east_opt(3 * 3600).expect("UTC+03:00 is valid");
    let day = last_business_day(Utc::now().with_timezone(&market_offset).date_naive());
    collect(global, &options.db, day, day).await
}

pub async fn backfill(global: &GlobalArgs, dataset: Backfill) -> anyhow::Result<()> {
    let Backfill::Prices { from, to, options } = dataset;
    let (from, to) = (parse_date(&from)?, parse_date(&to)?);
    anyhow::ensure!(
        (1..=3660).contains(&((to - from).num_days() + 1)),
        "invalid_query: provide an ordered inclusive range of at most 3660 days"
    );
    collect(global, &options.db, from, to).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_raw_success_without_treating_error_or_shape_as_empty() {
        let day = parse_date("2026-06-01").unwrap();
        assert!(
            validate(
                json!({"errorCode":null,"errorMessage":null,"resultList":[]}),
                day,
                day
            )
            .unwrap()
            .is_empty()
        );
        for invalid in [
            json!({}),
            json!({"resultList":null}),
            json!({"errorCode":1,"resultList":[]}),
            json!({"errorMessage":"synthetic failure","resultList":[]}),
            json!({"resultList":[{"fonKodu":"AAA","tarih":"2026-06-02","fiyat":1}]}),
            json!({"resultList":[{"fonKodu":"AAA","tarih":"2026-06-01","fiyat":"1e999"}]}),
            json!({"resultList":[{"fonKodu":"AAA","tarih":"2026-06-01","fiyat":0}]}),
            json!({"resultList":[{"fonKodu":"AAA","tarih":"2026-06-01","fiyat":1},{"fonKodu":"aaa","tarih":"2026-06-01","fiyat":2}]}),
        ] {
            assert!(validate(invalid.clone(), day, day).is_none(), "{invalid}");
        }
        let valid = json!({"resultList":[{"fonKodu":"AAA","tarih":"2026-06-01","fiyat":1},{"fonKodu":"aaa","tarih":"2026-06-01","fiyat":1}]});
        assert_eq!(
            validate(valid, day, day).unwrap(),
            vec![("AAA".into(), day, 1.0)]
        );
    }
}
