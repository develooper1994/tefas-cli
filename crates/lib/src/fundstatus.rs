//! Fund status lookups shared by the `status` / `funds` / `changes` commands
//! and the HTTP API.

use std::collections::HashMap;
use std::path::Path;

use crate::status::{
    FundChange, FundRegistry, PlatformListing, PlatformStatus, diff_registries,
    fetch_all_platform_lists, fetch_platform_list, fetch_registry, parse_trading_text,
};
use crate::{FundpageJob, NetworkClient, run_fundpage_batch};
use serde_json::{Value, json};

/// Status of each fund code: platform list entry plus (optionally) the
/// buy/sell state read from the fund's detail page.
pub async fn fund_status(
    client: &NetworkClient,
    base_url: &str,
    codes: &[String],
    with_page: bool,
    network_concurrency: usize,
) -> crate::Result<Vec<Value>> {
    let lists: HashMap<String, PlatformListing> = fetch_all_platform_lists(client, base_url)
        .await?
        .into_iter()
        .map(|l| (l.code.clone(), l))
        .collect();

    let codes: Vec<String> = codes.iter().map(|c| c.trim().to_uppercase()).collect();
    let mut pages: HashMap<String, Result<Value, String>> = HashMap::new();
    if with_page {
        let jobs = codes
            .iter()
            .map(|c| FundpageJob {
                code: c.clone(),
                html_save_dest: None,
            })
            .collect();
        for (code, res) in
            run_fundpage_batch(client, base_url, jobs, network_concurrency.max(1), 2, true).await
        {
            pages.insert(code, res.map_err(|e| format!("{e:#}")));
        }
    }

    Ok(codes
        .iter()
        .map(|code| {
            let listing = lists.get(code);
            let mut out = json!({
                "code": code,
                "name": listing.map(|l| l.name.clone()),
                "founder": listing.map(|l| l.founder.clone()),
                "platform_status": listing.map(|l| l.status.as_str()),
                "platform_status_text": listing.and_then(|l| l.raw.get("durum").cloned()),
                "since": listing.and_then(|l| l.since.clone()),
                "listed_on_tefas": listing.is_some(),
            });
            match pages.get(code) {
                Some(Ok(page)) => {
                    let text = page
                        .pointer("/profile/platform_islem_durumu_raw")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    out["trading"] = if text.is_empty() {
                        Value::Null
                    } else {
                        parse_trading_text(text).to_json()
                    };
                    if out["name"].is_null() {
                        out["name"] = page.pointer("/fon_adi").cloned().unwrap_or(Value::Null);
                    }
                }
                Some(Err(e)) => out["page_error"] = Value::String(e.clone()),
                None => {}
            }
            out
        })
        .collect())
}

/// Platform list filtered by status (`None` = all three lists).
pub async fn fund_list(
    client: &NetworkClient,
    base_url: &str,
    status: Option<PlatformStatus>,
) -> crate::Result<Vec<Value>> {
    let rows = match status {
        Some(s) => fetch_platform_list(client, base_url, s).await?,
        None => fetch_all_platform_lists(client, base_url).await?,
    };
    Ok(rows.iter().map(PlatformListing::to_json).collect())
}

/// Outcome of comparing the live fund registry against a saved one.
#[non_exhaustive]
pub struct ChangeReport {
    /// Capture time of the previous registry (RFC 3339); `None` if there was none.
    pub previous_capture: Option<String>,
    /// Capture time of the current registry (RFC 3339).
    pub current_capture: String,
    /// Number of funds in the current registry.
    pub fund_count: usize,
    /// Differences found; empty on a baseline run.
    pub changes: Vec<FundChange>,
    /// True if no previous state existed and a baseline was saved.
    pub baseline_created: bool,
}

impl ChangeReport {
    /// JSON object with the report fields and the changes.
    pub fn to_json(&self) -> Value {
        json!({
            "previous_capture": self.previous_capture,
            "current_capture": self.current_capture,
            "fund_count": self.fund_count,
            "baseline_created": self.baseline_created,
            "changes": self.changes.iter().map(FundChange::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Capture the registry now, diff it against `state` (if it exists) and,
/// when `update` is set, save the new capture to `state`.
pub async fn fund_changes(
    client: &NetworkClient,
    base_url: &str,
    state: &Path,
    update: bool,
) -> crate::Result<ChangeReport> {
    let current = fetch_registry(client, base_url).await?;
    let existed = state.exists();
    let previous = if existed {
        Some(FundRegistry::load(state)?)
    } else {
        None
    };
    let changes = previous
        .as_ref()
        .map(|p| diff_registries(p, &current))
        .unwrap_or_default();
    if update || previous.is_none() {
        current.save(state)?;
    }
    Ok(ChangeReport {
        previous_capture: previous.map(|p| p.captured_at),
        current_capture: current.captured_at.clone(),
        fund_count: current.funds.len(),
        changes,
        baseline_created: !existed,
    })
}
