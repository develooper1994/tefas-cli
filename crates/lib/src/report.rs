//! Reports: a self-contained HTML price timeline with KAP disclosures
//! marked on it, and the weekly fund bulletin (Markdown).

use std::collections::HashMap;
use std::path::Path;

use chrono::{Duration, Local, NaiveDate};
use serde_json::{Value, json};

use crate::NetworkClient;
use crate::analysis::{FUND_TYPES, Fetcher, Platform, PricePoint, flows, num};
use crate::fundstatus::fund_changes;

// ── KAP events ──────────────────────────────────────────────────────────────

/// A disclosure to mark on a timeline.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct KapEvent {
    /// `YYYY-MM-DD`
    pub date: String,
    /// Disclosure title.
    pub title: String,
    /// URL of the disclosure, if any.
    pub link: Option<String>,
}

/// Read disclosures from kap-cli / kapetl JSON output (or any array of
/// objects with a date and a title). Accepted keys: date `time`,
/// `publish_time`, `publishDate`, `date`, `tarih`; title `title`, `subject`,
/// `summary`, `konu`, `baslik`; link `link`, `url`.
pub fn parse_kap_events(v: &Value) -> Vec<KapEvent> {
    let items = v
        .as_array()
        .cloned()
        .or_else(|| {
            ["rows", "data", "disclosures", "items"]
                .iter()
                .find_map(|k| v.get(*k).and_then(Value::as_array).cloned())
        })
        .unwrap_or_default();
    let pick = |o: &Value, keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            o.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
    };
    let mut out: Vec<KapEvent> = items
        .iter()
        .filter_map(|o| {
            let raw = pick(o, &["time", "publish_time", "publishDate", "date", "tarih"])?;
            Some(KapEvent {
                date: normalize_date(&raw)?,
                title: pick(o, &["title", "subject", "summary", "konu", "baslik"])
                    .unwrap_or_else(|| "KAP bildirimi".into()),
                link: pick(o, &["link", "url"]).or_else(|| {
                    o.get("disclosureIndex")
                        .or_else(|| o.get("disclosure_index"))
                        .and_then(|i| i.as_i64())
                        .map(|i| format!("https://www.kap.org.tr/tr/Bildirim/{i}"))
                }),
            })
        })
        .collect();
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

/// `2026-12-04 18:30`, `04.12.2026 18:30:00`, `04/12/2026` → `2026-12-04`.
pub fn normalize_date(s: &str) -> Option<String> {
    let d = s.split([' ', 'T']).next()?;
    if d.len() == 10 && d.as_bytes()[4] == b'-' {
        return Some(d.to_string());
    }
    let p: Vec<&str> = d.split(['.', '/', '-']).collect();
    if p.len() == 3 && p[2].len() == 4 && p[0].len() <= 2 && p[1].len() <= 2 {
        return Some(format!("{}-{:0>2}-{:0>2}", p[2], p[1], p[0]));
    }
    None
}

// ── Timeline ────────────────────────────────────────────────────────────────

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Standalone HTML page: price line with a marker per KAP disclosure and a
/// table of the disclosures. No external scripts or fonts.
pub fn timeline_html(code: &str, name: &str, prices: &[PricePoint], events: &[KapEvent]) -> String {
    let (w, h, pad) = (960.0_f64, 360.0_f64, 48.0_f64);
    let mut svg = String::new();
    if prices.len() >= 2 {
        let min = prices.iter().map(|p| p.price).fold(f64::INFINITY, f64::min);
        let max = prices
            .iter()
            .map(|p| p.price)
            .fold(f64::NEG_INFINITY, f64::max);
        let span = if max > min { max - min } else { 1.0 };
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
        let d0 = day(&prices[0].date).unwrap_or_default();
        let d1 = day(&prices[prices.len() - 1].date).unwrap_or_default();
        let days = ((d1 - d0).num_days().max(1)) as f64;
        let x = |d: &str| {
            day(d)
                .map(|v| pad + (v - d0).num_days() as f64 / days * (w - 2.0 * pad))
                .unwrap_or(pad)
        };
        let y = |p: f64| h - pad - (p - min) / span * (h - 2.0 * pad);
        let path: Vec<String> = prices
            .iter()
            .map(|p| format!("{:.1},{:.1}", x(&p.date), y(p.price)))
            .collect();
        svg.push_str(&format!(
            r#"<svg viewBox="0 0 {w} {h}" role="img" aria-label="{code} fiyat grafiği">"#
        ));
        for i in 0..=4 {
            let v = min + span * i as f64 / 4.0;
            let yy = y(v);
            svg.push_str(&format!(
                r#"<line x1="{pad}" x2="{}" y1="{yy:.1}" y2="{yy:.1}" class="grid"/><text x="4" y="{:.1}" class="axis">{v:.4}</text>"#,
                w - pad,
                yy + 4.0
            ));
        }
        svg.push_str(&format!(
            r#"<text x="{pad}" y="{}" class="axis">{}</text><text x="{}" y="{}" class="axis" text-anchor="end">{}</text>"#,
            h - 16.0,
            prices[0].date,
            w - pad,
            h - 16.0,
            prices[prices.len() - 1].date
        ));
        svg.push_str(&format!(
            r#"<polyline points="{}" class="line"/>"#,
            path.join(" ")
        ));
        for (i, e) in events.iter().enumerate() {
            if e.date < prices[0].date || e.date > prices[prices.len() - 1].date {
                continue;
            }
            let xx = x(&e.date);
            svg.push_str(&format!(
                r##"<a href="#ev{i}"><line x1="{xx:.1}" x2="{xx:.1}" y1="{pad}" y2="{:.1}" class="ev"/><circle cx="{xx:.1}" cy="{pad}" r="5" class="dot"><title>{} — {}</title></circle></a>"##,
                h - pad,
                e.date,
                esc(&e.title)
            ));
        }
        svg.push_str("</svg>");
    } else {
        svg.push_str("<p>Fiyat verisi yok.</p>");
    }
    let first = prices.first().map(|p| p.price);
    let last = prices.last().map(|p| p.price);
    let change = first
        .zip(last)
        .filter(|(a, _)| *a > 0.0)
        .map(|(a, b)| format!("{:+.2}%", (b / a - 1.0) * 100.0))
        .unwrap_or_default();
    let rows: String = events
        .iter()
        .enumerate()
        .rev()
        .map(|(i, e)| {
            let price = prices
                .iter()
                .rev()
                .find(|p| p.date <= e.date)
                .map(|p| format!("{:.4}", p.price))
                .unwrap_or_default();
            let title = match &e.link {
                Some(l) => format!(r#"<a href="{}">{}</a>"#, esc(l), esc(&e.title)),
                None => esc(&e.title),
            };
            format!(
                r#"<tr id="ev{i}"><td>{}</td><td class="num">{price}</td><td>{title}</td></tr>"#,
                e.date
            )
        })
        .collect();
    format!(
        r#"<!doctype html>
<html lang="tr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{code} zaman çizelgesi</title>
<style>
:root{{--bg:#fff;--fg:#1c1c1e;--muted:#6b6b70;--line:#0b6bcb;--ev:#d9480f;--grid:#e6e6ea}}
@media (prefers-color-scheme:dark){{:root{{--bg:#151517;--fg:#ececf0;--muted:#9a9aa2;--line:#5aa2ff;--ev:#ff8a50;--grid:#2a2a2e}}}}
body{{margin:0;padding:16px;background:var(--bg);color:var(--fg);font:15px/1.5 system-ui,sans-serif;max-width:1000px;margin-inline:auto}}
h1{{font-size:20px;margin:0 0 4px}} .sub{{color:var(--muted);margin:0 0 16px}}
svg{{width:100%;height:auto}} .line{{fill:none;stroke:var(--line);stroke-width:2}}
.grid{{stroke:var(--grid)}} .axis{{fill:var(--muted);font-size:11px}}
.ev{{stroke:var(--ev);stroke-dasharray:3 3;opacity:.7}} .dot{{fill:var(--ev)}}
table{{border-collapse:collapse;width:100%;margin-top:16px}} td,th{{border-bottom:1px solid var(--grid);padding:6px 8px;text-align:left;vertical-align:top}}
.num{{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}} a{{color:var(--line)}}
</style></head><body>
<h1>{code} — {name}</h1>
<p class="sub">{n} gün, değişim {change}. Turuncu çizgiler KAP bildirimleridir ({e} bildirim). Kaynak: TEFAS (tefas-cli), KAP (kap-cli).</p>
{svg}
<table><thead><tr><th>Tarih</th><th class="num">Fiyat</th><th>Bildirim</th></tr></thead><tbody>{rows}</tbody></table>
</body></html>
"#,
        code = esc(code),
        name = esc(name),
        n = prices.len(),
        e = events.len(),
    )
}

// ── Weekly bulletin ─────────────────────────────────────────────────────────

/// Weekly % change per fund from a multi-day `fonGnlBlgSiraliGetirDosya`
/// result: first vs last available price in the rows.
pub fn weekly_moves(rows: &[Value]) -> Vec<(String, String, f64)> {
    let mut first: HashMap<String, (String, f64, String)> = HashMap::new();
    let mut last: HashMap<String, (String, f64)> = HashMap::new();
    for r in rows {
        let (Some(code), Some(date), Some(price)) = (
            r.get("fonKodu").and_then(Value::as_str),
            r.get("tarih").and_then(Value::as_str),
            r.get("fiyat").and_then(num),
        ) else {
            continue;
        };
        if price <= 0.0 {
            continue;
        }
        let name = r
            .get("fonUnvan")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let f = first
            .entry(code.to_string())
            .or_insert((date.to_string(), price, name));
        if date < f.0.as_str() {
            f.0 = date.to_string();
            f.1 = price;
        }
        let l = last
            .entry(code.to_string())
            .or_insert((date.to_string(), price));
        if date > l.0.as_str() {
            *l = (date.to_string(), price);
        }
    }
    let mut out: Vec<(String, String, f64)> = first
        .into_iter()
        .filter_map(|(code, (d0, p0, name))| {
            let (d1, p1) = last.get(&code)?;
            (d1 > &d0).then(|| (code, name, (p1 / p0 - 1.0) * 100.0))
        })
        .collect();
    out.sort_by(|a, b| b.2.total_cmp(&a.2));
    out
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|")
}

/// Build the weekly bulletin. Returns (JSON data, Markdown text).
pub async fn bulletin(
    client: &NetworkClient,
    base_url: &str,
    registry: Option<&Path>,
    update_registry: bool,
    kap: &[KapEvent],
    top: usize,
) -> crate::Result<(Value, String)> {
    let f = Fetcher::new(client, base_url);
    let today = Local::now().date_naive();
    let to = today - Duration::days(1);
    let from = today - Duration::days(9);
    let (a, b) = (
        from.format("%Y%m%d").to_string(),
        to.format("%Y%m%d").to_string(),
    );
    let mut moves = Vec::new();
    for ty in FUND_TYPES {
        if let Ok(rows) = f.daily(ty, Some(&a), Some(&b)).await {
            moves.extend(
                weekly_moves(&rows)
                    .into_iter()
                    .map(|(c, n, p)| (c, n, p, ty)),
            );
        }
    }
    // Ignore implausible jumps (splits, data errors) in the rankings.
    moves.retain(|m| m.2.abs() < 80.0);
    moves.sort_by(|x, y| y.2.total_cmp(&x.2));
    let to_json = |v: &[(String, String, f64, &str)]| -> Vec<Value> {
        v.iter()
            .map(|(c, n, p, t)| json!({"code": c, "name": n, "change_pct": (p * 100.0).round() / 100.0, "fund_type": t}))
            .collect()
    };
    let gainers = to_json(&moves.iter().take(top).cloned().collect::<Vec<_>>());
    let losers = to_json(&moves.iter().rev().take(top).cloned().collect::<Vec<_>>());

    let changes = match registry {
        Some(p) => Some(fund_changes(client, base_url, p, update_registry).await?),
        None => None,
    };
    let tefas_flows = flows(&f, Platform::Tefas, None).await.ok();
    let befas_flows = flows(&f, Platform::Befas, None).await.ok();
    let week_start = (today - Duration::days(7)).format("%Y-%m-%d").to_string();
    let recent_kap: Vec<&KapEvent> = kap.iter().filter(|e| e.date >= week_start).collect();

    let data = json!({
        "generated": today.format("%Y-%m-%d").to_string(),
        "period": {"from": a, "to": b},
        "funds_compared": moves.len(),
        "gainers": gainers,
        "losers": losers,
        "changes": changes.as_ref().map(|c| c.to_json()),
        "flows": {"tefas": tefas_flows, "befas": befas_flows},
        "kap": recent_kap.iter().map(|e| json!({"date": e.date, "title": e.title, "link": e.link})).collect::<Vec<_>>(),
    });

    let mut md = format!(
        "# Haftalık Fon Bülteni — {}\n\n_Dönem: {} – {} · {} fon karşılaştırıldı · Kaynak: TEFAS (tefas-cli)_\n\n",
        today.format("%d.%m.%Y"),
        from.format("%d.%m.%Y"),
        to.format("%d.%m.%Y"),
        moves.len()
    );
    for (title, list) in [
        ("En çok kazandıranlar", &data["gainers"]),
        ("En çok kaybettirenler", &data["losers"]),
    ] {
        md.push_str(&format!(
            "## {title}\n\n| Kod | Fon | Tür | Haftalık |\n|---|---|---|---:|\n"
        ));
        for r in list.as_array().into_iter().flatten() {
            md.push_str(&format!(
                "| {} | {} | {} | {:+.2}% |\n",
                r["code"].as_str().unwrap_or(""),
                md_cell(r["name"].as_str().unwrap_or("")),
                r["fund_type"].as_str().unwrap_or(""),
                r["change_pct"].as_f64().unwrap_or(0.0)
            ));
        }
        md.push('\n');
    }
    md.push_str("## Kapanan, açılan ve değişen fonlar\n\n");
    match &changes {
        Some(c) if c.baseline_created => md.push_str(&format!(
            "İlk kayıt oluşturuldu ({} fon); değişiklikler gelecek bültenden itibaren listelenecek.\n\n",
            c.fund_count
        )),
        Some(c) if c.changes.is_empty() => md.push_str("Bu hafta değişiklik yok.\n\n"),
        Some(c) => {
            for ch in &c.changes {
                md.push_str(&format!("- **{}** — {}\n", ch.code(), md_cell(&ch.describe())));
            }
            md.push('\n');
        }
        None => md.push_str("_Fon listesi karşılaştırması için `--registry` verin._\n\n"),
    }
    md.push_str("## Para akışı (fon türüne göre işlem hacmi)\n\n");
    for (label, fl) in [("TEFAS", &tefas_flows), ("BEFAS", &befas_flows)] {
        let Some(fl) = fl else { continue };
        md.push_str(&format!(
            "**{label}** — {}. hafta, toplam {:.0} TL{}\n\n| Fon türü | Hacim (TL) | Pay | Önceki haftaya göre |\n|---|---:|---:|---:|\n",
            fl["week"],
            fl["total"].as_f64().unwrap_or(0.0),
            fl["total_change_pct"]
                .as_f64()
                .map(|c| format!(" ({c:+.2}%)"))
                .unwrap_or_default()
        ));
        for r in fl["by_type"].as_array().into_iter().flatten().take(8) {
            md.push_str(&format!(
                "| {} | {:.0} | {:.1}% | {} |\n",
                md_cell(r["fund_type"].as_str().unwrap_or("")),
                r["volume"].as_f64().unwrap_or(0.0),
                r["share_pct"].as_f64().unwrap_or(0.0),
                r["change_pct"]
                    .as_f64()
                    .map(|c| format!("{c:+.2}%"))
                    .unwrap_or_else(|| "-".into())
            ));
        }
        md.push('\n');
    }
    if !recent_kap.is_empty() {
        md.push_str("## Öne çıkan KAP bildirimleri\n\n");
        for e in &recent_kap {
            match &e.link {
                Some(l) => md.push_str(&format!("- {} — [{}]({l})\n", e.date, md_cell(&e.title))),
                None => md.push_str(&format!("- {} — {}\n", e.date, md_cell(&e.title))),
            }
        }
        md.push('\n');
    }
    md.push_str("---\n_Yatırım tavsiyesi değildir. Getiriler geçmiş performanstır._\n");
    Ok((data, md))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kap_events_from_kapetl_rows() {
        let v = json!([
            {"time":"2026-12-04 18:30:00","code":"TLY","title":"Özel Durum Açıklaması","link":"https://www.kap.org.tr/tr/Bildirim/1"},
            {"publishDate":"01.12.2026 10:00:00","subject":"Unvan değişikliği","disclosureIndex": 7},
            {"foo": 1}
        ]);
        let e = parse_kap_events(&v);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].date, "2026-12-01");
        assert_eq!(
            e[0].link.as_deref(),
            Some("https://www.kap.org.tr/tr/Bildirim/7")
        );
        assert_eq!(e[1].title, "Özel Durum Açıklaması");
        assert_eq!(normalize_date("4/7/2025"), Some("2025-07-04".into()));
    }

    #[test]
    fn timeline_has_markers_and_escapes() {
        let p = vec![
            PricePoint {
                date: "2026-11-01".into(),
                price: 1.0,
            },
            PricePoint {
                date: "2026-12-01".into(),
                price: 1.2,
            },
        ];
        let e = vec![KapEvent {
            date: "2026-11-15".into(),
            title: "<b>x</b>".into(),
            link: None,
        }];
        let html = timeline_html("TLY", "A & B", &p, &e);
        assert!(html.contains("<polyline"));
        assert!(html.contains("&lt;b&gt;x&lt;/b&gt;"));
        assert!(html.contains("A &amp; B"));
        assert!(html.contains("+20.00%"));
    }

    #[test]
    fn weekly_moves_use_first_and_last_day() {
        let rows = vec![
            json!({"fonKodu":"A","fonUnvan":"a","tarih":"2026-12-04","fiyat":1.1}),
            json!({"fonKodu":"A","fonUnvan":"a","tarih":"2026-11-27","fiyat":1.0}),
            json!({"fonKodu":"B","fonUnvan":"b","tarih":"2026-12-04","fiyat":2.0}),
        ];
        let m = weekly_moves(&rows);
        assert_eq!(m.len(), 1);
        assert!((m[0].2 - 10.0).abs() < 1e-9);
    }
}
