//! Analyses built on the bulk TEFAS endpoints: fund screening (also from a
//! Turkish sentence), portfolio-similarity ("fon röntgeni"), real returns,
//! money flows by fund type and the closed-fund report ("mezarlık").

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};
use serde_json::{Map, Value, json};

use crate::status::{PlatformStatus, fetch_all_platform_lists, fold};
use crate::{NetworkClient, Operation};

/// Fund families TEFAS lists: securities funds, pension funds, ETFs.
pub const FUND_TYPES: [&str; 3] = ["YAT", "EMK", "BYF"];

// ── Fetching ────────────────────────────────────────────────────────────────

/// Thin wrapper that runs an [`Operation`] with field overrides.
pub struct Fetcher<'a> {
    client: &'a NetworkClient,
    base_url: String,
}

impl<'a> Fetcher<'a> {
    /// Create a fetcher for `client`; trailing slashes of `base_url` are trimmed.
    pub fn new(client: &'a NetworkClient, base_url: &str) -> Self {
        Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    /// The underlying network client.
    pub fn client(&self) -> &NetworkClient {
        self.client
    }

    /// Base URL without a trailing slash.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Run `op` with its default payload, overriding the fields in `overrides`.
    pub async fn op(&self, op: Operation, overrides: Value) -> crate::Result<Value> {
        let mut payload = op.default_payload();
        if let (Some(dst), Value::Object(src)) = (payload.as_object_mut(), overrides) {
            for (k, v) in src {
                dst.insert(k, v);
            }
        }
        let spec = op.spec();
        let url = if spec.endpoint.starts_with("http") {
            spec.endpoint.to_string()
        } else {
            format!("{}{}", self.base_url, spec.endpoint)
        };
        self.client
            .post_json_with_referer(&url, spec.referer, &payload)
            .await
    }

    /// Return table for every fund of `fund_type` (TEFAS and non-TEFAS).
    pub async fn returns(&self, fund_type: &str) -> crate::Result<Vec<Value>> {
        let v = self
            .op(
                Operation::FonGetiriBazliBilgiGetir,
                json!({"fonTipi": fund_type, "islem": null}),
            )
            .await?;
        Ok(rows(&v))
    }

    /// Management fee / expense table for every fund of `fund_type`.
    pub async fn fees(&self, fund_type: &str) -> crate::Result<Vec<Value>> {
        let v = self
            .op(
                Operation::FonYonetimBazliBilgiGetir,
                json!({"fonTipi": fund_type, "islem": null}),
            )
            .await?;
        Ok(rows(&v))
    }

    /// Portfolio allocation (% per asset class) of every fund of `fund_type`.
    pub async fn allocations(
        &self,
        fund_type: &str,
        date: Option<&str>,
    ) -> crate::Result<Vec<Value>> {
        let mut o = json!({"fonTipi": fund_type});
        if let Some(d) = date {
            o["basTarih"] = json!(d);
            o["bitTarih"] = json!(d);
        }
        let v = self.op(Operation::DagilimSiraliGetirDosya, o).await?;
        Ok(rows(&v))
    }

    /// Price, shares, investors and size of every fund of `fund_type` on a
    /// day (`YYYYMMDD`, default: last business day). With `to`, a range.
    pub async fn daily(
        &self,
        fund_type: &str,
        date: Option<&str>,
        to: Option<&str>,
    ) -> crate::Result<Vec<Value>> {
        let mut o = json!({"fonTipi": fund_type});
        if let Some(d) = date {
            o["basTarih"] = json!(d);
            o["bitTarih"] = json!(to.unwrap_or(d));
        }
        let v = self.op(Operation::FonGnlBlgSiraliGetirDosya, o).await?;
        Ok(rows(&v))
    }

    /// Daily price history of one fund for the last `months` months.
    pub async fn price_history(&self, code: &str, months: u32) -> crate::Result<Vec<PricePoint>> {
        let v = self
            .op(
                Operation::FonFiyatBilgiGetir,
                json!({"fonKodu": code.to_uppercase(), "periyod": months}),
            )
            .await?;
        let mut out: Vec<PricePoint> = rows(&v)
            .iter()
            .filter_map(|r| {
                Some(PricePoint {
                    date: r.get("tarih")?.as_str()?.chars().take(10).collect(),
                    price: num(r.get("fiyat")?)?,
                })
            })
            .collect();
        out.sort_by(|a, b| a.date.cmp(&b.date));
        out.dedup_by(|a, b| a.date == b.date);
        Ok(out)
    }

    /// Trading volume by fund type for one ISO week.
    pub async fn type_volumes(
        &self,
        platform: Platform,
        year: i32,
        week: u32,
    ) -> crate::Result<Vec<(String, f64)>> {
        let op = match platform {
            Platform::Tefas => Operation::GetFplFonTurBazliIslemHacmi,
            Platform::Befas => Operation::GetBefasFonTurBazliIslemHacmi,
        };
        let v = self
            .op(
                op,
                json!({"yil": year.to_string(), "hafta": week.to_string()}),
            )
            .await?;
        Ok(rows(&v)
            .iter()
            .filter_map(|r| {
                Some((
                    r.get("fonTuru")?.as_str()?.trim().to_string(),
                    num(r.get("islemHacmi")?)?,
                ))
            })
            // The response carries its own "Toplam" (total) row.
            .filter(|(name, _)| fold(name) != "toplam")
            .collect())
    }
}

/// One day of a price series.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct PricePoint {
    /// Date of the price, `YYYY-MM-DD`.
    pub date: String,
    /// Fund unit price in TRY.
    pub price: f64,
}

/// The rows of a TEFAS response: `resultList`, `data` or `data.resultList`.
pub fn rows(v: &Value) -> Vec<Value> {
    for p in ["/resultList", "/data/resultList", "/data"] {
        if let Some(a) = v.pointer(p).and_then(Value::as_array) {
            return a.clone();
        }
    }
    v.as_array().cloned().unwrap_or_default()
}

/// TEFAS risk level (1..=7) from its JSON number; anything else is `None`.
fn risk_level(x: f64) -> Option<u8> {
    (1.0..=7.0).contains(&x).then(|| {
        // In range 1..=7 by the check above, so the cast is exact after rounding.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let r = x.round() as u8;
        r
    })
}

/// Number from a JSON number or a Turkish/English numeric string
/// (`"1,50"`, `"%2.1"`, `"1.234,5"`). `"-"` and empty give `None`.
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => parse_tr_number(s),
        _ => None,
    }
}

/// Parse a Turkish/English numeric string (`"1,50"`, `"%2.1"`, `"1.234,5"`); `"-"` and empty give `None`.
pub fn parse_tr_number(s: &str) -> Option<f64> {
    let t: String = s
        .trim()
        .trim_start_matches('%')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if t.is_empty() || t == "-" {
        return None;
    }
    let normalized = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        t
    };
    normalized.parse().ok()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

// ── Screening ───────────────────────────────────────────────────────────────

/// Return periods the returns table provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Period {
    /// One month.
    M1,
    /// Three months.
    M3,
    /// Six months.
    M6,
    /// Year to date.
    Ytd,
    /// One year.
    Y1,
    /// Three years.
    Y3,
    /// Five years.
    Y5,
}

impl Period {
    /// All periods, shortest first.
    pub const ALL: [Period; 7] = [
        Period::M1,
        Period::M3,
        Period::M6,
        Period::Ytd,
        Period::Y1,
        Period::Y3,
        Period::Y5,
    ];

    /// Field in `fonGetiriBazliBilgiGetir` rows.
    pub fn field(self) -> &'static str {
        match self {
            Period::M1 => "getiri1a",
            Period::M3 => "getiri3a",
            Period::M6 => "getiri6a",
            Period::Ytd => "getiriyb",
            Period::Y1 => "getiri1y",
            Period::Y3 => "getiri3y",
            Period::Y5 => "getiri5y",
        }
    }

    /// Short label such as `1m`, `3m`, `ytd`, `1y`.
    pub fn as_str(self) -> &'static str {
        match self {
            Period::M1 => "1m",
            Period::M3 => "3m",
            Period::M6 => "6m",
            Period::Ytd => "ytd",
            Period::Y1 => "1y",
            Period::Y3 => "3y",
            Period::Y5 => "5y",
        }
    }

    /// Parse a period label (`1m`, `3a`, `ytd`, `yilbasi`, `12ay`, ...); `None` if unknown.
    pub fn parse(s: &str) -> Option<Self> {
        match fold(s).replace(' ', "").as_str() {
            "1m" | "1a" | "1ay" => Some(Period::M1),
            "3m" | "3a" | "3ay" => Some(Period::M3),
            "6m" | "6a" | "6ay" => Some(Period::M6),
            "ytd" | "yb" | "yilbasi" => Some(Period::Ytd),
            "1y" | "1yil" | "12m" | "12ay" => Some(Period::Y1),
            "3y" | "3yil" => Some(Period::Y3),
            "5y" | "5yil" => Some(Period::Y5),
            _ => None,
        }
    }
}

/// Structured fund filter. Every field is optional; empty = all funds.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ScreenQuery {
    /// `YAT`, `EMK` or `BYF`; `None` = `YAT`.
    pub fund_type: Option<String>,
    /// Substrings of the fund category (`fonTurAciklama`), any match.
    pub categories: Vec<String>,
    /// Substring of the fund name.
    pub name: Option<String>,
    /// Founder code (e.g. `AKP`) or name substring.
    pub founder: Option<String>,
    /// Minimum return per period, %; a fund must meet all of them.
    pub min_return: Vec<(Period, f64)>,
    /// Maximum return per period, %; a fund must stay within all of them.
    pub max_return: Vec<(Period, f64)>,
    /// Maximum applied yearly management fee, %.
    pub max_fee: Option<f64>,
    /// Only TEFAS-traded funds when `Some(true)`, only non-TEFAS when `Some(false)`; `None` = either.
    pub tefas: Option<bool>,
    /// Minimum risk value (1-7).
    pub min_risk: Option<u8>,
    /// Maximum risk value (1-7).
    pub max_risk: Option<u8>,
    /// Period to sort by, descending; `None` = server order.
    pub sort: Option<Period>,
    /// Maximum number of rows to return.
    pub limit: Option<usize>,
}

impl ScreenQuery {
    /// Serialize the query to a JSON object.
    pub fn to_json(&self) -> Value {
        let ret = |v: &[(Period, f64)]| -> Value {
            v.iter()
                .map(|(p, x)| (p.as_str().to_string(), json!(x)))
                .collect::<Map<_, _>>()
                .into()
        };
        json!({
            "fund_type": self.fund_type.clone().unwrap_or_else(|| "YAT".into()),
            "categories": self.categories,
            "name": self.name,
            "founder": self.founder,
            "min_return": ret(&self.min_return),
            "max_return": ret(&self.max_return),
            "max_fee": self.max_fee,
            "tefas": self.tefas,
            "min_risk": self.min_risk,
            "max_risk": self.max_risk,
            "sort": self.sort.map(Period::as_str),
            "limit": self.limit,
        })
    }
}

/// Fund categories recognised in sentences: (word in the sentence,
/// substring of `fonTurAciklama`).
const CATEGORY_WORDS: &[(&str, &str)] = &[
    ("hisse", "hisse"),
    ("altin", "altin"),
    ("kiymetli maden", "kiymetli maden"),
    ("para piyasasi", "para piyasasi"),
    ("borclanma", "borclanma"),
    ("tahvil", "borclanma"),
    ("eurobond", "eurobond"),
    ("katilim", "katilim"),
    ("serbest", "serbest"),
    ("degisken", "degisken"),
    ("karma", "karma"),
    ("fon sepeti", "fon sepeti"),
    ("endeks", "endeks"),
    ("girisim", "girisim"),
    ("gayrimenkul", "gayrimenkul"),
    ("kira sertifika", "kira sertifika"),
    ("doviz", "doviz"),
];

/// Turn a Turkish sentence into a [`ScreenQuery`] with simple rules, e.g.
/// `"son 1 yılda %50'den fazla getirmiş, yönetim ücreti %2'nin altında,
/// TEFAS'ta işlem gören hisse fonları, en iyi 10"`.
pub fn parse_natural(text: &str) -> ScreenQuery {
    let t = fold(text);
    let mut q = ScreenQuery::default();

    if t.contains("emeklilik") || t.contains("bes ") || t.ends_with("bes") {
        q.fund_type = Some("EMK".into());
    } else if t.contains("borsa yatirim") || t.contains("byf") {
        q.fund_type = Some("BYF".into());
    }
    // Whole words plus plural/adjective suffixes, so "altında" (below) is
    // not read as "altın" (gold).
    let all = format!(" {} ", words(&t).join(" "));
    const SUFFIXES: [&str; 10] = [
        "", "lar", "ler", "li", "lu", "i", "u", "fon", "fonu", "fonlari",
    ];
    for (word, cat) in CATEGORY_WORDS {
        let hit = SUFFIXES
            .iter()
            .any(|suf| all.contains(&format!(" {word}{suf} ")));
        if hit && !q.categories.iter().any(|c| c == cat) {
            q.categories.push((*cat).to_string());
        }
    }
    if t.contains("tefas disi") || t.contains("tefasta islem gormeyen") {
        q.tefas = Some(false);
    } else if t.contains("tefas") {
        q.tefas = Some(true);
    }
    if t.contains("dusuk risk") {
        q.max_risk = Some(3);
    } else if t.contains("yuksek risk") {
        q.min_risk = Some(5);
    }
    for (i, w) in words(&t).iter().enumerate() {
        if (matches!(w.as_str(), "ilk" | "en iyi" | "top") || (w == "iyi" && i > 0))
            && let Some(n) = words(&t).get(i + 1).and_then(|n| n.parse::<usize>().ok())
        {
            q.limit = Some(n);
        }
    }

    for clause in t.split([',', ';', '\n']).flat_map(|c| c.split(" ve ")) {
        let pct = percent_in(clause);
        let is_fee = ["ucret", "gider", "masraf", "kesinti"]
            .iter()
            .any(|w| clause.contains(w));
        let is_risk = clause.contains("risk");
        // "fazla" contains "az", so look for the upward words first.
        let phrase = format!(" {} ", words(clause).join(" "));
        let below = if phrase.contains(" en fazla ") {
            true
        } else if phrase.contains(" en az ")
            || ["fazla", "uzer", "ustu", "asan", "+"]
                .iter()
                .any(|w| clause.contains(w))
        {
            false
        } else {
            ["alt", "az", "dusuk", "asmayan", "max"]
                .iter()
                .any(|w| clause.contains(w))
        };
        if is_risk {
            if let Some(n) = first_int(clause)
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=7).contains(n))
            {
                if below {
                    q.max_risk = Some(n);
                } else {
                    q.min_risk = Some(n);
                }
            }
            continue;
        }
        let Some(pct) = pct else { continue };
        if is_fee {
            q.max_fee = Some(pct);
            continue;
        }
        let period = period_in(clause).unwrap_or(Period::Y1);
        if below {
            q.max_return.push((period, pct));
        } else {
            q.min_return.push((period, pct));
        }
        q.sort.get_or_insert(period);
    }
    if t.contains("en cok kazandiran") || t.contains("en iyi") {
        q.sort.get_or_insert(period_in(&t).unwrap_or(Period::Y1));
    }
    q
}

fn words(t: &str) -> Vec<String> {
    t.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn first_int(t: &str) -> Option<u32> {
    words(t).iter().find_map(|w| w.parse().ok())
}

/// `%50`, `% 50`, `50%`, `yüzde 50` → 50.0
fn percent_in(t: &str) -> Option<f64> {
    let chars: Vec<char> = t.chars().collect();
    let read_num = |start: usize| -> Option<f64> {
        let mut j = start;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        let begin = j;
        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == ',' || chars[j] == '.') {
            j += 1;
        }
        parse_tr_number(&chars[begin..j].iter().collect::<String>())
    };
    for (i, c) in chars.iter().enumerate() {
        if *c == '%'
            && let Some(n) = read_num(i + 1)
        {
            return Some(n);
        }
    }
    if let Some(i) = t.find("yuzde") {
        return read_num(t[..i + 5].chars().count());
    }
    let w = words(t);
    w.windows(2)
        .find(|p| p[1] == "%")
        .and_then(|p| parse_tr_number(&p[0]))
}

fn period_in(t: &str) -> Option<Period> {
    let t = t.replace("yilda", "yil").replace("ayda", "ay");
    let pairs = [
        ("yilbasi", Period::Ytd),
        ("yil basi", Period::Ytd),
        ("5 yil", Period::Y5),
        ("3 yil", Period::Y3),
        ("12 ay", Period::Y1),
        ("1 yil", Period::Y1),
        ("yillik", Period::Y1),
        ("son yil", Period::Y1),
        ("6 ay", Period::M6),
        ("3 ay", Period::M3),
        ("1 ay", Period::M1),
        ("aylik", Period::M1),
        ("son ay", Period::M1),
    ];
    pairs.iter().find(|(w, _)| t.contains(w)).map(|(_, p)| *p)
}

/// One screened fund.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct FundRow {
    /// Fund code, e.g. `TLY`.
    pub code: String,
    /// Fund name.
    pub name: String,
    /// Fund category (`fonTurAciklama`).
    pub category: String,
    /// Founder name, if known.
    pub founder: Option<String>,
    /// Whether the fund is traded on TEFAS, if known.
    pub tefas: Option<bool>,
    /// Risk value (1-7), if known.
    pub risk: Option<u8>,
    /// Return per period, %; periods without data are absent.
    pub returns: BTreeMap<Period, f64>,
    /// Applied yearly management fee, %.
    pub fee: Option<f64>,
    /// Cap on total expenses, %.
    pub expense_cap: Option<f64>,
}

impl FundRow {
    /// Serialize the row to a JSON object.
    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "name": self.name,
            "category": self.category,
            "founder": self.founder,
            "tefas": self.tefas,
            "risk": self.risk,
            "returns": self.returns.iter().map(|(p, v)| (p.as_str().to_string(), json!(v))).collect::<Map<_,_>>(),
            "fee": self.fee,
            "expense_cap": self.expense_cap,
        })
    }
}

/// Returns + fees of every fund of `fund_type`, joined by code.
pub async fn fund_table(f: &Fetcher<'_>, fund_type: &str) -> crate::Result<Vec<FundRow>> {
    let returns = f.returns(fund_type).await?;
    let fees: HashMap<String, Value> = f
        .fees(fund_type)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| (s(&r, "fonKodu"), r))
        .collect();
    Ok(join_table(&returns, &fees))
}

/// Pure join used by [`fund_table`].
pub fn join_table(returns: &[Value], fees: &HashMap<String, Value>) -> Vec<FundRow> {
    returns
        .iter()
        .filter_map(|r| {
            let code = s(r, "fonKodu");
            if code.is_empty() {
                return None;
            }
            let fee_row = fees.get(&code);
            Some(FundRow {
                name: s(r, "fonUnvan"),
                category: s(r, "fonTurAciklama"),
                founder: fee_row.map(|f| s(f, "kurucuKod")).filter(|x| !x.is_empty()),
                tefas: r.get("tefasDurum").and_then(Value::as_bool),
                risk: r.get("riskDegeri").and_then(num).and_then(risk_level),
                returns: Period::ALL
                    .iter()
                    .filter_map(|p| Some((*p, num(r.get(p.field())?)?)))
                    .collect(),
                fee: fee_row.and_then(|f| f.get("uygulananYu1Y")).and_then(num),
                expense_cap: fee_row
                    .and_then(|f| f.get("fonTopGiderKesoran"))
                    .and_then(num),
                code,
            })
        })
        .collect()
}

/// Apply `q` to `table` (pure; see [`screen`]).
pub fn filter_table(table: Vec<FundRow>, q: &ScreenQuery) -> Vec<FundRow> {
    let cats: Vec<String> = q.categories.iter().map(|c| fold(c)).collect();
    let name = q.name.as_deref().map(fold);
    let founder = q.founder.as_deref().map(fold);
    let mut out: Vec<FundRow> = table
        .into_iter()
        .filter(|r| {
            let cat = fold(&r.category);
            let title = fold(&r.name);
            (cats.is_empty() || cats.iter().any(|c| cat.contains(c) || title.contains(c)))
                && name.as_ref().is_none_or(|n| title.contains(n))
                && founder.as_ref().is_none_or(|f| {
                    r.founder.as_deref().map(fold).is_some_and(|x| &x == f) || title.contains(f)
                })
                && q.tefas
                    .is_none_or(|t| r.tefas == Some(t) || (!t && r.tefas.is_none()))
                && q.min_risk.is_none_or(|m| r.risk.is_some_and(|x| x >= m))
                && q.max_risk.is_none_or(|m| r.risk.is_some_and(|x| x <= m))
                && q.max_fee.is_none_or(|m| r.fee.is_some_and(|x| x <= m))
                && q.min_return
                    .iter()
                    .all(|(p, m)| r.returns.get(p).is_some_and(|x| x >= m))
                && q.max_return
                    .iter()
                    .all(|(p, m)| r.returns.get(p).is_some_and(|x| x <= m))
        })
        .collect();
    let sort = q.sort.unwrap_or(Period::Y1);
    out.sort_by(|a, b| {
        let va = a.returns.get(&sort).copied().unwrap_or(f64::NEG_INFINITY);
        let vb = b.returns.get(&sort).copied().unwrap_or(f64::NEG_INFINITY);
        vb.total_cmp(&va)
    });
    if let Some(n) = q.limit {
        out.truncate(n);
    }
    out
}

/// Fetch the fund table for the query's fund type and filter it.
pub async fn screen(f: &Fetcher<'_>, q: &ScreenQuery) -> crate::Result<Vec<FundRow>> {
    let ty = q.fund_type.as_deref().unwrap_or("YAT");
    Ok(filter_table(fund_table(f, ty).await?, q))
}

// ── Similarity ("fon röntgeni") ─────────────────────────────────────────────

/// Asset-class codes in `dagilimSiraliGetirDosya` rows with Turkish labels.
/// Codes not listed here are shown as-is.
pub const ASSET_LABELS: &[(&str, &str)] = &[
    ("hs", "Hisse Senedi"),
    ("yhs", "Yabancı Hisse Senedi"),
    ("dt", "Devlet Tahvili"),
    ("hb", "Hazine Bonosu"),
    ("db", "Döviz Bazlı Devlet İç Borçlanma"),
    ("dot", "Dövize Ödemeli Tahvil"),
    ("eut", "Eurobond"),
    ("ost", "Özel Sektör Tahvili"),
    ("fb", "Finansman Bonosu"),
    ("bb", "Banka Bonosu"),
    ("vdm", "Varlığa Dayalı Menkul Kıymet"),
    ("kks", "Kamu Kira Sertifikası"),
    ("kkstl", "Kamu Kira Sertifikası (TL)"),
    ("kksd", "Kamu Kira Sertifikası (Döviz)"),
    ("osks", "Özel Sektör Kira Sertifikası"),
    ("km", "Kıymetli Madenler"),
    ("kmbyf", "Kıymetli Madenler BYF"),
    ("r", "Repo"),
    ("tr", "Ters Repo"),
    ("tpp", "Takasbank Para Piyasası"),
    ("bpp", "Borsa Para Piyasası"),
    ("vm", "Vadeli Mevduat"),
    ("vmtl", "Vadeli Mevduat (TL)"),
    ("vmd", "Vadeli Mevduat (Döviz)"),
    ("vmau", "Vadeli Mevduat (Altın)"),
    ("kh", "Katılım Hesabı"),
    ("khtl", "Katılım Hesabı (TL)"),
    ("khd", "Katılım Hesabı (Döviz)"),
    ("khau", "Katılım Hesabı (Altın)"),
    ("fkb", "Fon Katılma Belgesi"),
    ("byf", "Borsa Yatırım Fonu"),
    ("yyf", "Yabancı Yatırım Fonu"),
    ("ybyf", "Yabancı Borsa Yatırım Fonu"),
    ("yba", "Yabancı Borçlanma Aracı"),
    ("ymk", "Yabancı Menkul Kıymet"),
    ("gsyy", "Girişim Sermayesi Yatırımı"),
    ("gsykb", "Girişim Sermayesi Katılma Belgesi"),
    ("gyy", "Gayrimenkul Yatırımı"),
    ("gykb", "Gayrimenkul Katılma Belgesi"),
    ("gas", "Gayrimenkul Sertifikası"),
    ("vint", "Vadeli İşlem Nakit Teminatı"),
    ("d", "Döviz"),
    ("t", "Diğer"),
];

/// Turkish label of an asset-allocation code; unknown codes are returned unchanged.
pub fn asset_label(code: &str) -> String {
    ASSET_LABELS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, l)| (*l).to_string())
        .unwrap_or_else(|| code.to_string())
}

/// Allocation vector of a row: asset code -> %, non-zero entries only.
pub fn allocation_of(row: &Value) -> BTreeMap<String, f64> {
    let skip = ["fonKodu", "fonUnvan", "tarih", "bilFiyat"];
    row.as_object()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !skip.contains(&k.as_str()))
                .filter_map(|(k, v)| Some((k.clone(), num(v)?)))
                .filter(|(_, v)| *v > 0.0)
                .collect()
        })
        .unwrap_or_default()
}

/// Cosine similarity of two allocation vectors, 0..1.
pub fn cosine(a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>) -> f64 {
    let dot: f64 = a.iter().filter_map(|(k, x)| b.get(k).map(|y| x * y)).sum();
    let na = a.values().map(|x| x * x).sum::<f64>().sqrt();
    let nb = b.values().map(|x| x * x).sum::<f64>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

/// Overlap of two allocations: sum of min(%) per asset class, 0..100.
pub fn overlap(a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>) -> f64 {
    a.iter()
        .filter_map(|(k, x)| b.get(k).map(|y| x.min(*y)))
        .sum()
}

/// Funds whose portfolios look most like `code`'s.
pub async fn similar(
    f: &Fetcher<'_>,
    code: &str,
    top: usize,
    cheaper_only: bool,
    with: &[String],
) -> crate::Result<Value> {
    let code = code.trim().to_uppercase();
    let mut alloc_rows = Vec::new();
    let mut table = Vec::new();
    let mut target_type = None;
    for ty in FUND_TYPES {
        let rows = f.allocations(ty, None).await.unwrap_or_default();
        if target_type.is_none() && rows.iter().any(|r| s(r, "fonKodu") == code) {
            target_type = Some(ty);
            table = fund_table(f, ty).await.unwrap_or_default();
            alloc_rows = rows;
            break;
        }
    }
    let Some(ty) = target_type else {
        return Err(crate::Error::NotFound(format!(
            "{code}: no portfolio allocation found (YAT/EMK/BYF)"
        )));
    };
    let info: HashMap<&str, &FundRow> = table.iter().map(|r| (r.code.as_str(), r)).collect();
    let allocs: Vec<(String, String, BTreeMap<String, f64>)> = alloc_rows
        .iter()
        .map(|r| (s(r, "fonKodu"), s(r, "fonUnvan"), allocation_of(r)))
        .filter(|(_, _, a)| !a.is_empty())
        .collect();
    let target = allocs
        .iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, _, a)| a.clone())
        .unwrap_or_default();
    let target_fee = info.get(code.as_str()).and_then(|r| r.fee);
    let with: Vec<String> = with.iter().map(|w| w.trim().to_uppercase()).collect();

    let mut matches: Vec<Value> = allocs
        .iter()
        .filter(|(c, _, _)| *c != code)
        .filter(|(c, _, _)| with.is_empty() || with.contains(c))
        .filter_map(|(c, name, a)| {
            let row = info.get(c.as_str());
            let fee = row.and_then(|r| r.fee);
            if cheaper_only && !matches!((fee, target_fee), (Some(x), Some(t)) if x < t) {
                return None;
            }
            Some(json!({
                "code": c,
                "name": name,
                "similarity": (cosine(&target, a) * 1000.0).round() / 1000.0,
                "overlap_pct": (overlap(&target, a) * 10.0).round() / 10.0,
                "fee": fee,
                "return_1y": row.and_then(|r| r.returns.get(&Period::Y1).copied()),
                "tefas": row.and_then(|r| r.tefas),
            }))
        })
        .collect();
    matches.sort_by(|a, b| {
        b["similarity"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["similarity"].as_f64().unwrap_or(0.0))
    });
    matches.truncate(top);
    let target_row = info.get(code.as_str());
    Ok(json!({
        "code": code,
        "fund_type": ty,
        "name": target_row.map(|r| r.name.clone()),
        "fee": target_fee,
        "return_1y": target_row.and_then(|r| r.returns.get(&Period::Y1).copied()),
        "allocation": target.iter().map(|(k, v)| json!({"asset": k, "label": asset_label(k), "pct": v})).collect::<Vec<_>>(),
        "similar": matches,
    }))
}

// ── Real returns ────────────────────────────────────────────────────────────

/// Inflation-adjusted return: `(1+r)/(1+cpi) - 1`, all in %.
pub fn real_return(nominal_pct: f64, cpi_pct: f64) -> f64 {
    ((1.0 + nominal_pct / 100.0) / (1.0 + cpi_pct / 100.0) - 1.0) * 100.0
}

/// Funds ranked by real return over `period` given inflation `cpi_pct` for
/// the same period. TEFAS returns are already net of fund expenses; the fee
/// column is shown for reference.
pub fn real_return_table(
    table: &[FundRow],
    period: Period,
    cpi_pct: f64,
    codes: &[String],
) -> Vec<Value> {
    let codes: Vec<String> = codes.iter().map(|c| c.to_uppercase()).collect();
    let mut out: Vec<Value> = table
        .iter()
        .filter(|r| codes.is_empty() || codes.contains(&r.code))
        .filter_map(|r| {
            let nominal = *r.returns.get(&period)?;
            Some(json!({
                "code": r.code,
                "name": r.name,
                "category": r.category,
                "nominal": nominal,
                "real": (real_return(nominal, cpi_pct) * 100.0).round() / 100.0,
                "beats_inflation": nominal > cpi_pct,
                "fee": r.fee,
            }))
        })
        .collect();
    out.sort_by(|a, b| {
        b["real"]
            .as_f64()
            .unwrap_or(f64::NEG_INFINITY)
            .total_cmp(&a["real"].as_f64().unwrap_or(f64::NEG_INFINITY))
    });
    out
}

// ── Money flows ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
/// Trading platform of the money-flow statistics.
pub enum Platform {
    /// TEFAS (investment funds).
    Tefas,
    /// BEFAS (pension funds).
    Befas,
}

impl Platform {
    /// Parse a platform name (`tefas`/`fpl`, `befas`/`bes`); `None` if unknown.
    pub fn parse(s: &str) -> Option<Self> {
        match fold(s).as_str() {
            "tefas" | "fpl" => Some(Self::Tefas),
            "befas" | "bes" => Some(Self::Befas),
            _ => None,
        }
    }
    /// Lowercase platform name, `tefas` or `befas`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tefas => "tefas",
            Self::Befas => "befas",
        }
    }
}

/// ISO year/week of the last completed week before `today`.
pub fn previous_iso_week(today: NaiveDate) -> (i32, u32) {
    let w = (today - Duration::days(7)).iso_week();
    (w.year(), w.week())
}

/// The ISO week before (`year`, `week`).
pub fn week_before(year: i32, week: u32) -> (i32, u32) {
    let monday = NaiveDate::from_isoywd_opt(year, week, Weekday::Mon)
        .unwrap_or_else(|| Local::now().date_naive());
    let w = (monday - Duration::days(7)).iso_week();
    (w.year(), w.week())
}

/// Compare two weeks of volume by fund type (pure).
pub fn compare_flows(current: &[(String, f64)], previous: &[(String, f64)]) -> Vec<Value> {
    let total: f64 = current.iter().map(|(_, v)| v).sum();
    let prev: HashMap<&str, f64> = previous.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let mut out: Vec<Value> = current
        .iter()
        .map(|(k, v)| {
            let p = prev.get(k.as_str()).copied();
            json!({
                "fund_type": k,
                "volume": v,
                "share_pct": if total > 0.0 { (v / total * 10000.0).round() / 100.0 } else { 0.0 },
                "previous": p,
                "change_pct": p.filter(|p| *p > 0.0).map(|p| ((v / p - 1.0) * 10000.0).round() / 100.0),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b["volume"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["volume"].as_f64().unwrap_or(0.0))
    });
    out
}

/// Weekly volume by fund type vs the week before.
pub async fn flows(
    f: &Fetcher<'_>,
    platform: Platform,
    week: Option<(i32, u32)>,
) -> crate::Result<Value> {
    let (y, w) = week.unwrap_or_else(|| previous_iso_week(Local::now().date_naive()));
    let (py, pw) = week_before(y, w);
    let cur = f.type_volumes(platform, y, w).await?;
    let prev = f.type_volumes(platform, py, pw).await.unwrap_or_default();
    let total: f64 = cur.iter().map(|(_, v)| v).sum();
    let prev_total: f64 = prev.iter().map(|(_, v)| v).sum();
    Ok(json!({
        "platform": platform.as_str(),
        "year": y,
        "week": w,
        "total": total,
        "previous_total": prev_total,
        "total_change_pct": if prev_total > 0.0 { Some(((total / prev_total - 1.0) * 10000.0).round() / 100.0) } else { None },
        "by_type": compare_flows(&cur, &prev),
    }))
}

// ── Graveyard ───────────────────────────────────────────────────────────────

/// Closed (işleme kapalı) and passive funds grouped by founder and year.
pub async fn graveyard(client: &NetworkClient, base_url: &str) -> crate::Result<Value> {
    let lists = fetch_all_platform_lists(client, base_url).await?;
    let mut by_founder: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut by_year: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut recent = Vec::new();
    for l in &lists {
        let e = by_founder.entry(l.founder.clone()).or_default();
        match l.status {
            PlatformStatus::Active => e.0 += 1,
            PlatformStatus::Closed => e.1 += 1,
            PlatformStatus::Passive => e.2 += 1,
        }
        if l.status != PlatformStatus::Active {
            let year = l
                .since
                .as_deref()
                .map(|d| d[..4.min(d.len())].to_string())
                .unwrap_or_else(|| "?".into());
            let y = by_year.entry(year).or_default();
            if l.status == PlatformStatus::Closed {
                y.0 += 1;
            } else {
                y.1 += 1;
            }
            recent.push(l.to_json());
        }
    }
    recent.sort_by(|a, b| b["since"].as_str().cmp(&a["since"].as_str()));
    let mut founders: Vec<Value> = by_founder
        .into_iter()
        .filter(|(_, (_, c, p))| c + p > 0)
        .map(|(name, (a, c, p))| {
            json!({
                "founder": name,
                "active": a,
                "closed": c,
                "passive": p,
                "closed_share_pct": ((c + p) as f64 / (a + c + p) as f64 * 1000.0).round() / 10.0,
            })
        })
        .collect();
    founders.sort_by(|a, b| {
        (b["closed"].as_u64().unwrap_or(0) + b["passive"].as_u64().unwrap_or(0))
            .cmp(&(a["closed"].as_u64().unwrap_or(0) + a["passive"].as_u64().unwrap_or(0)))
    });
    Ok(json!({
        "active": lists.iter().filter(|l| l.status == PlatformStatus::Active).count(),
        "closed": lists.iter().filter(|l| l.status == PlatformStatus::Closed).count(),
        "passive": lists.iter().filter(|l| l.status == PlatformStatus::Passive).count(),
        "by_founder": founders,
        "by_year": by_year.into_iter().rev().map(|(y, (c, p))| json!({"year": y, "closed": c, "passive": p})).collect::<Vec<_>>(),
        "recent": recent.into_iter().take(30).collect::<Vec<_>>(),
    }))
}

/// Closure-risk score 0..100 from a fund's recent history: shrinking size,
/// leaving investors and a small fund all raise it. Inputs are the oldest
/// and newest (size, investors) in the window.
pub fn closure_risk(first: (f64, f64), last: (f64, f64)) -> f64 {
    let (s0, i0) = first;
    let (s1, i1) = last;
    let size_drop = if s0 > 0.0 {
        (1.0 - s1 / s0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let inv_drop = if i0 > 0.0 {
        (1.0 - i1 / i0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // Under ~10M TL a fund is small; under 1M TL, tiny.
    let small = if s1 <= 0.0 {
        1.0
    } else {
        (1.0 - (s1.log10() - 6.0) / 2.0).clamp(0.0, 1.0)
    };
    let few = if i1 <= 0.0 {
        1.0
    } else {
        (1.0 - i1.log10() / 3.0).clamp(0.0, 1.0)
    };
    ((size_drop * 0.4 + inv_drop * 0.25 + small * 0.2 + few * 0.15) * 1000.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_level_rounds_inside_1_to_7_and_rejects_the_rest() {
        assert_eq!(risk_level(1.0), Some(1));
        assert_eq!(risk_level(7.0), Some(7));
        assert_eq!(risk_level(3.4), Some(3));
        assert_eq!(risk_level(3.6), Some(4));
        for x in [0.0, 0.99, 7.01, 8.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(risk_level(x), None, "{x}");
        }
    }

    #[test]
    fn natural_language_screen_is_parsed() {
        let q = parse_natural(
            "Son 1 yılda %50'den fazla getirmiş, yönetim ücreti %2'nin altında, TEFAS'ta işlem gören hisse fonları, en iyi 10",
        );
        assert_eq!(q.min_return, vec![(Period::Y1, 50.0)]);
        assert_eq!(q.max_fee, Some(2.0));
        assert_eq!(q.tefas, Some(true));
        assert_eq!(q.categories, vec!["hisse".to_string()]);
        assert_eq!(q.limit, Some(10));
        assert_eq!(q.fund_type, None);

        let q = parse_natural("emeklilik altın fonları 3 ayda %5 altında, düşük riskli");
        assert_eq!(q.fund_type.as_deref(), Some("EMK"));
        assert_eq!(q.max_return, vec![(Period::M3, 5.0)]);
        assert_eq!(q.max_risk, Some(3));
        assert!(q.categories.contains(&"altin".to_string()));
    }

    #[test]
    fn turkish_numbers() {
        assert_eq!(parse_tr_number("1,50"), Some(1.5));
        assert_eq!(parse_tr_number("1.234,5"), Some(1234.5));
        assert_eq!(parse_tr_number("%2.1"), Some(2.1));
        assert_eq!(parse_tr_number("-"), None);
        assert_eq!(percent_in("yuzde 30 uzeri"), Some(30.0));
        assert_eq!(percent_in("%12,5 alti"), Some(12.5));
    }

    #[test]
    fn join_filter_sort() {
        let returns = vec![
            json!({"fonKodu":"AAA","fonUnvan":"A HISSE SENEDI FONU","fonTurAciklama":"Hisse Senedi Fonu","tefasDurum":true,"getiri1y":60.0,"riskDegeri":"6"}),
            json!({"fonKodu":"BBB","fonUnvan":"B HISSE","fonTurAciklama":"Hisse Senedi Fonu","tefasDurum":true,"getiri1y":80.0,"riskDegeri":"6"}),
            json!({"fonKodu":"CCC","fonUnvan":"C PARA","fonTurAciklama":"Para Piyasası Fonu","tefasDurum":true,"getiri1y":45.0,"riskDegeri":"1"}),
        ];
        let fees: HashMap<String, Value> = [
            (
                "AAA".to_string(),
                json!({"uygulananYu1Y":"1,5","kurucuKod":"XYZ"}),
            ),
            ("BBB".to_string(), json!({"uygulananYu1Y":"3,0"})),
        ]
        .into_iter()
        .collect();
        let t = join_table(&returns, &fees);
        let q = parse_natural("son 1 yılda %50 üzeri, ücret %2 altı hisse");
        let r = filter_table(t.clone(), &q);
        assert_eq!(
            r.iter().map(|x| x.code.as_str()).collect::<Vec<_>>(),
            ["AAA"]
        );
        let r = filter_table(t, &ScreenQuery::default());
        assert_eq!(r[0].code, "BBB");
    }

    #[test]
    fn similarity_and_real_return() {
        let a: BTreeMap<String, f64> = [("hs".into(), 90.0), ("tpp".into(), 10.0)].into();
        let b: BTreeMap<String, f64> = [("hs".into(), 85.0), ("r".into(), 15.0)].into();
        assert!(cosine(&a, &b) > 0.95);
        assert_eq!(overlap(&a, &b), 85.0);
        assert!((real_return(50.0, 25.0) - 20.0).abs() < 1e-9);
        let row =
            json!({"fonKodu":"X","fonUnvan":"x","tarih":"2026-01-01","hs":90.5,"dt":null,"r":0});
        assert_eq!(allocation_of(&row).len(), 1);
    }

    #[test]
    fn flows_and_weeks() {
        let cur = vec![("Hisse".to_string(), 300.0), ("Para".to_string(), 100.0)];
        let prev = vec![("Hisse".to_string(), 150.0)];
        let f = compare_flows(&cur, &prev);
        assert_eq!(f[0]["change_pct"], json!(100.0));
        assert_eq!(f[0]["share_pct"], json!(75.0));
        assert!(f[1]["change_pct"].is_null());
        assert_eq!(week_before(2026, 1), (2025, 52));
        let d = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        assert_eq!(previous_iso_week(d), (2026, 48));
    }

    #[test]
    fn closure_risk_orders_funds() {
        let healthy = closure_risk((5e9, 50_000.0), (5.5e9, 52_000.0));
        let dying = closure_risk((50e6, 300.0), (8e6, 120.0));
        assert!(dying > 60.0, "{dying}");
        assert!(healthy < 10.0, "{healthy}");
    }
}
