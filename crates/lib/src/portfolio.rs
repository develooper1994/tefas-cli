//! "Portföyüm" — value a list of holdings and raise alerts when a fund is
//! closed to trading, closed for selling, in liquidation or drops sharply.

use serde_json::{Value, json};

use crate::NetworkClient;
use crate::analysis::{Fetcher, PricePoint};
use crate::fundstatus::fund_status;

/// One position: units held and (optionally) the average cost per unit.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Holding {
    /// Fund code.
    pub code: String,
    /// Number of units held.
    pub quantity: f64,
    /// Average cost per unit, if known.
    pub cost: Option<f64>,
}

impl Holding {
    /// A position of `quantity` units of `code`, optionally with its unit cost.
    pub fn new(code: impl Into<String>, quantity: f64, cost: Option<f64>) -> Self {
        Self {
            code: code.into(),
            quantity,
            cost,
        }
    }
}

/// Parse a portfolio file. Either JSON (`[{"code":"TLY","quantity":10,
/// "cost":2.5}]`) or one holding per line: `CODE QUANTITY [COST]`
/// (separators: space, tab, `,`, `;`, `:` or `=`; `#` starts a comment;
/// Turkish decimals such as `1.250,5` are accepted).
pub fn parse_portfolio(text: &str) -> crate::Result<Vec<Holding>> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed)?;
        let items = v
            .get("holdings")
            .and_then(Value::as_array)
            .or_else(|| v.as_array())
            .cloned()
            .unwrap_or_default();
        return items
            .iter()
            .map(|h| {
                let code = h
                    .get("code")
                    .or_else(|| h.get("fonKodu"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("holding without code: {h}"))?;
                let n = |k: &str| h.get(k).and_then(crate::analysis::num);
                Ok(Holding {
                    code: code.trim().to_uppercase(),
                    quantity: n("quantity").or_else(|| n("adet")).unwrap_or(0.0),
                    cost: n("cost").or_else(|| n("maliyet")),
                })
            })
            .collect();
    }
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || matches!(c, ';' | ':' | '=' | '\t'))
            .filter(|p| !p.is_empty())
            .collect();
        // A comma is a separator unless it is the decimal mark of a number.
        let parts: Vec<String> = if parts.len() == 1 {
            parts[0].split(',').map(str::to_string).collect()
        } else {
            parts
                .iter()
                .map(|p| p.trim_matches(',').to_string())
                .collect()
        };
        let code = parts[0].to_uppercase();
        let qty = parts
            .get(1)
            .and_then(|q| crate::analysis::parse_tr_number(q))
            .ok_or_else(|| anyhow::anyhow!("line {}: expected `CODE QUANTITY [COST]`", i + 1))?;
        out.push(Holding {
            code,
            quantity: qty,
            cost: parts
                .get(2)
                .and_then(|c| crate::analysis::parse_tr_number(c)),
        });
    }
    Ok(out)
}

/// Percent change from `a` to `b`.
fn pct(a: f64, b: f64) -> Option<f64> {
    (a > 0.0).then(|| ((b / a - 1.0) * 10000.0).round() / 100.0)
}

/// Price `days` calendar days before the last point (closest earlier day).
fn price_days_back(series: &[PricePoint], days: i64) -> Option<f64> {
    let last = series.last()?;
    let last_d = chrono::NaiveDate::parse_from_str(&last.date, "%Y-%m-%d").ok()?;
    let target = last_d - chrono::Duration::days(days);
    series
        .iter()
        .rev()
        .find(|p| {
            chrono::NaiveDate::parse_from_str(&p.date, "%Y-%m-%d")
                .map(|d| d <= target)
                .unwrap_or(false)
        })
        .map(|p| p.price)
}

/// Alerts for one holding (pure, see [`evaluate`]).
pub fn alerts_for(
    status: &Value,
    change_1d: Option<f64>,
    change_1w: Option<f64>,
    drop_pct: f64,
) -> Vec<String> {
    let mut a = Vec::new();
    match status["platform_status"].as_str() {
        Some("isleme_kapali") => a.push(format!(
            "işleme kapalı ({} tarihinden beri)",
            status["since"].as_str().unwrap_or("?")
        )),
        Some("pasif") => a.push("pasif".to_string()),
        None if status["listed_on_tefas"] == json!(false) => {
            a.push("TEFAS platform listelerinde yok".to_string())
        }
        _ => {}
    }
    let t = &status["trading"];
    if t["sell_open"] == json!(false) {
        a.push("satışa (bozuma) kapalı".to_string());
    }
    if t["buy_open"] == json!(false) {
        a.push("alıma kapalı".to_string());
    }
    if t["liquidation"] == json!(true) {
        a.push("tasfiye sürecinde".to_string());
    }
    if let Some(c) = change_1d.filter(|c| *c <= -drop_pct) {
        a.push(format!("günlük düşüş %{c:.2}"));
    }
    if let Some(c) = change_1w.filter(|c| *c <= -2.0 * drop_pct) {
        a.push(format!("haftalık düşüş %{c:.2}"));
    }
    a
}

/// Value the holdings and collect alerts. `drop_pct` is the daily drop that
/// triggers an alert (weekly: twice that). `with_page` also reads each fund
/// page for the buy/sell state.
pub async fn evaluate(
    client: &NetworkClient,
    base_url: &str,
    holdings: &[Holding],
    drop_pct: f64,
    with_page: bool,
) -> crate::Result<Value> {
    let f = Fetcher::new(client, base_url);
    let codes: Vec<String> = holdings.iter().map(|h| h.code.clone()).collect();
    let statuses = fund_status(client, base_url, &codes, with_page, 4).await?;
    let mut rows = Vec::new();
    let (mut total, mut total_cost, mut prev_total) = (0.0, 0.0, 0.0);
    let mut all_alerts = Vec::new();
    for (h, st) in holdings.iter().zip(statuses.iter()) {
        let series = f.price_history(&h.code, 1).await.unwrap_or_default();
        let last = series.last().map(|p| p.price);
        let prev = series.len().checked_sub(2).map(|i| series[i].price);
        let week = price_days_back(&series, 7);
        let month = series.first().map(|p| p.price);
        let value = last.map(|p| p * h.quantity);
        let c1d = prev.zip(last).and_then(|(a, b)| pct(a, b));
        let c1w = week.zip(last).and_then(|(a, b)| pct(a, b));
        let alerts = alerts_for(st, c1d, c1w, drop_pct);
        if let Some(v) = value {
            total += v;
            prev_total += prev.unwrap_or(last.unwrap_or(0.0)) * h.quantity;
            if let Some(c) = h.cost {
                total_cost += c * h.quantity;
            }
        }
        for a in &alerts {
            all_alerts.push(json!({"code": h.code, "alert": a}));
        }
        rows.push(json!({
            "code": h.code,
            "name": st["name"],
            "quantity": h.quantity,
            "price": last,
            "date": series.last().map(|p| p.date.clone()),
            "value": value,
            "change_1d": c1d,
            "change_1w": c1w,
            "change_1m": month.zip(last).and_then(|(a, b)| pct(a, b)),
            "cost": h.cost,
            "pnl": h.cost.zip(value).map(|(c, v)| v - c * h.quantity),
            "pnl_pct": h.cost.zip(last).and_then(|(c, p)| pct(c, p)),
            "platform_status": st["platform_status"],
            "trading": st.get("trading").cloned().unwrap_or(Value::Null),
            "alerts": alerts,
        }));
    }
    Ok(json!({
        "total_value": total,
        "change_1d": pct(prev_total, total),
        "total_cost": (total_cost > 0.0).then_some(total_cost),
        "pnl": (total_cost > 0.0).then_some(total - total_cost),
        "holdings": rows,
        "alerts": all_alerts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_and_json_portfolios() {
        let p = parse_portfolio("# fonlarım\nTLY 1200 2,75\nAAL;500\nmac: 10.5\n").unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(
            p[0],
            Holding {
                code: "TLY".into(),
                quantity: 1200.0,
                cost: Some(2.75)
            }
        );
        assert_eq!(p[1].quantity, 500.0);
        assert_eq!(p[2].code, "MAC");
        let j = parse_portfolio(r#"[{"code":"tly","quantity":"1.200,5","cost":3}]"#).unwrap();
        assert_eq!(j[0].quantity, 1200.5);
        assert!(parse_portfolio("TLY abc").is_err());
    }

    #[test]
    fn alerts_cover_closures_and_drops() {
        let st = json!({"platform_status":"isleme_kapali","since":"2025-07-04",
            "trading":{"buy_open":false,"sell_open":false,"liquidation":false}});
        let a = alerts_for(&st, Some(-6.0), Some(-3.0), 5.0);
        assert!(a.iter().any(|x| x.contains("işleme kapalı")));
        assert!(a.iter().any(|x| x.contains("satışa")));
        assert!(a.iter().any(|x| x.contains("günlük")));
        assert!(!a.iter().any(|x| x.contains("haftalık")));
        let ok = json!({"platform_status":"aktif","trading":{"buy_open":true,"sell_open":true}});
        assert!(alerts_for(&ok, Some(1.0), None, 5.0).is_empty());
    }

    #[test]
    fn price_lookback() {
        let s: Vec<PricePoint> = ["2026-11-20", "2026-11-27", "2026-12-03", "2026-12-04"]
            .iter()
            .enumerate()
            .map(|(i, d)| PricePoint {
                date: d.to_string(),
                price: 1.0 + i as f64,
            })
            .collect();
        assert_eq!(price_days_back(&s, 7), Some(2.0));
    }
}
