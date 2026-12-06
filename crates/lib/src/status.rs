//! Fund status: is a fund trading, closed to buying/selling, passive,
//! renamed?
//!
//! Where the site keeps this information (verified 2026-12-06):
//!
//! * `getFplFonList` with `{"durum": "1" | "0" | "2"}` lists every TEFAS fund
//!   as `AKTİF`, `PASİF` or `İŞLEME KAPALI`, with the date the status was set
//!   (pages *TEFAS Platform Duyuruları → Pasif Fonlar / İşleme Kapalı Fonlar*).
//! * The fund detail page (`/tr/fon-detayli-analiz/<CODE>`) shows the buy/sell
//!   state as free text, e.g. `TEFAS'ta işlem görüyor` or
//!   `Fon Alımına Kapalı, Fon Bozumuna Kapalı`. No public endpoint returns it;
//!   [`parse_trading_text`] turns it into flags.
//! * `fonGetiriBazliBilgiGetir` with `islem: null` lists every fund (also the
//!   ones not on TEFAS) with its current title and a `tefasDurum` flag.
//! * Renames, new funds and removed funds are not announced by any endpoint:
//!   [`FundRegistry`] + [`diff_registries`] detect them by comparing two
//!   captures taken at different times.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Context;
use serde_json::{Value, json};

use crate::NetworkClient;

/// Platform status from `getFplFonList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum PlatformStatus {
    /// `AKTİF`: listed and tradable on TEFAS.
    Active,
    /// `İŞLEME KAPALI`: listed but closed to trading.
    Closed,
    /// `PASİF`: passive / no longer offered.
    Passive,
}

impl PlatformStatus {
    /// Value of the `durum` request field for this status.
    pub fn request_code(self) -> &'static str {
        match self {
            Self::Active => "1",
            Self::Passive => "0",
            Self::Closed => "2",
        }
    }

    /// Stable lowercase identifier (`aktif`, `isleme_kapali`, `pasif`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "aktif",
            Self::Closed => "isleme_kapali",
            Self::Passive => "pasif",
        }
    }

    /// All statuses, in the order they are fetched.
    pub fn all() -> [PlatformStatus; 3] {
        [Self::Active, Self::Closed, Self::Passive]
    }

    /// Parse a CLI/API value (`aktif`, `active`, `kapali`, `closed`, `pasif`, ...).
    pub fn parse(s: &str) -> Option<Self> {
        match fold(s).replace([' ', '-'], "_").as_str() {
            "aktif" | "active" | "1" => Some(Self::Active),
            "kapali" | "isleme_kapali" | "closed" | "2" => Some(Self::Closed),
            "pasif" | "passive" | "0" => Some(Self::Passive),
            _ => None,
        }
    }

    /// Classify the `durum` text the API returns (`AKTİF`, `İŞLEME KAPALI`, `PASİF`).
    pub fn from_api_text(s: &str) -> Option<Self> {
        let f = fold(s);
        if f.contains("kapali") {
            Some(Self::Closed)
        } else if f.contains("pasif") {
            Some(Self::Passive)
        } else if f.contains("aktif") {
            Some(Self::Active)
        } else {
            None
        }
    }
}

/// Lower-case and strip Turkish diacritics so matching survives `İ/ı/Ş/...`.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            'Ş' | 'ş' => vec!['s'],
            'Ğ' | 'ğ' => vec!['g'],
            'Ü' | 'ü' => vec!['u'],
            'Ö' | 'ö' => vec!['o'],
            'Ç' | 'ç' => vec!['c'],
            other => other.to_lowercase().collect(),
        })
        .collect()
}

/// Buy/sell state read from the fund page's "Platform İşlem Durumu" text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct TradingState {
    /// Original text as shown on the site.
    pub text: String,
    /// `Some(true)` if the fund trades on TEFAS, `Some(false)` if not.
    pub on_tefas: Option<bool>,
    /// Buying (alım) open?
    pub buy_open: Option<bool>,
    /// Selling / redemption (satım / bozum / geri alım) open?
    pub sell_open: Option<bool>,
    /// The text mentions liquidation (tasfiye).
    pub liquidation: bool,
}

impl TradingState {
    /// JSON object with the fields plus a Turkish `summary`.
    pub fn to_json(&self) -> Value {
        json!({
            "text": self.text,
            "on_tefas": self.on_tefas,
            "buy_open": self.buy_open,
            "sell_open": self.sell_open,
            "liquidation": self.liquidation,
            "summary": self.summary(),
        })
    }

    /// Short Turkish summary such as `alım kapalı, satım açık`.
    pub fn summary(&self) -> String {
        let word = |v: Option<bool>| match v {
            Some(true) => "açık",
            Some(false) => "kapalı",
            None => "bilinmiyor",
        };
        let mut s = format!(
            "alım {}, satım {}",
            word(self.buy_open),
            word(self.sell_open)
        );
        if self.on_tefas == Some(false) {
            s.push_str(", TEFAS'ta işlem görmüyor");
        }
        if self.liquidation {
            s.push_str(", tasfiye");
        }
        s
    }
}

/// Interpret the free-text trading status shown on a fund page.
///
/// Handles the phrases seen on tefas.gov.tr (`TEFAS'ta işlem görüyor`,
/// `Fon Alımına Kapalı`, `Fon Bozumuna Kapalı`, `... Açık`, `işlem görmüyor`,
/// `İşleme Kapalı`, `tasfiye`) case- and diacritic-insensitively. Anything it
/// does not recognise is left as `None` so callers can show the raw text.
pub fn parse_trading_text(text: &str) -> TradingState {
    let f = fold(text);
    let mut st = TradingState {
        text: text.trim().to_string(),
        liquidation: f.contains("tasfiye"),
        ..Default::default()
    };

    let not_trading = f.contains("islem gormuyor")
        || f.contains("isleme kapali")
        || f.contains("islemlere kapali")
        || f.contains("isleme kapatil");
    if f.contains("islem goruyor") {
        st.on_tefas = Some(true);
        st.buy_open = Some(true);
        st.sell_open = Some(true);
    }
    if not_trading {
        st.on_tefas = Some(false);
        st.buy_open = Some(false);
        st.sell_open = Some(false);
    }

    // Each clause (split on , ; /) may set one side explicitly.
    for clause in f.split([',', ';', '/', '-']) {
        let clause = clause.trim();
        let closed = clause.contains("kapali") || clause.contains("kapatil");
        let open = clause.contains("acik") || clause.contains("acil");
        if !(closed || open) {
            continue;
        }
        let value = Some(open && !closed);
        let is_buy = clause.contains("alim") || clause.contains("alis");
        let is_sell = clause.contains("bozum")
            || clause.contains("satim")
            || clause.contains("satis")
            || clause.contains("geri al");
        if is_buy && !clause.contains("geri al") {
            st.buy_open = value;
        }
        if is_sell {
            st.sell_open = value;
        }
    }
    if st.on_tefas.is_none() && (st.buy_open.is_some() || st.sell_open.is_some()) {
        // Listed on the platform, even if one or both sides are closed.
        st.on_tefas = Some(true);
    }
    st
}

/// One row of `getFplFonList`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PlatformListing {
    /// Fund code, e.g. `TLY`.
    pub code: String,
    /// Fund name.
    pub name: String,
    /// Founder (kurucu) name.
    pub founder: String,
    /// Platform status of the fund.
    pub status: PlatformStatus,
    /// Date the status was set, `YYYY-MM-DD` when parseable.
    pub since: Option<String>,
    /// Original API row.
    pub raw: Value,
}

impl PlatformListing {
    /// JSON object with code, name, founder, platform status (id and original text) and `since`.
    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "name": self.name,
            "founder": self.founder,
            "platform_status": self.status.as_str(),
            "platform_status_text": self.raw.get("durum"),
            "since": self.since,
        })
    }
}

/// `"04/07/2025 10:20:36"` -> `"2025-07-04"`.
pub fn parse_tr_date(s: &str) -> Option<String> {
    let d = s.split_whitespace().next()?;
    let mut it = d.split(['/', '.']);
    let (dd, mm, yy) = (it.next()?, it.next()?, it.next()?);
    if dd.len() == 2 && mm.len() == 2 && yy.len() == 4 {
        Some(format!("{yy}-{mm}-{dd}"))
    } else {
        None
    }
}

fn str_field(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn api_url(base_url: &str, path: &str) -> String {
    format!("{}{}", base_url.trim_end_matches('/'), path)
}

const FPL_FON_LIST: &str = "/api/statistics/tefas/getFplFonList";
const FUND_RETURNS: &str = "/api/funds/fonGetiriBazliBilgiGetir";
const REFERER: &str = "https://www.tefas.gov.tr/tr/tefas-platform-duyurulari/isleme-kapali-fonlar";

/// Fetch the platform list for one status.
pub async fn fetch_platform_list(
    client: &NetworkClient,
    base_url: &str,
    status: PlatformStatus,
) -> crate::Result<Vec<PlatformListing>> {
    let payload = json!({"durum": status.request_code(), "dil": "TR"});
    let res = client
        .post_json_with_referer(&api_url(base_url, FPL_FON_LIST), REFERER, &payload)
        .await?;
    let rows = res
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let code = str_field(&row, &["fonKod", "fonKodu"]);
            if code.is_empty() {
                return None;
            }
            let durum = str_field(&row, &["durum"]);
            Some(PlatformListing {
                name: str_field(&row, &["unvan", "fonUnvan"]),
                founder: str_field(&row, &["kurucuAd"]),
                status: PlatformStatus::from_api_text(&durum).unwrap_or(status),
                since: parse_tr_date(&str_field(&row, &["tarih"])),
                code,
                raw: row,
            })
        })
        .collect())
}

/// Fetch all three platform lists (active, closed, passive).
pub async fn fetch_all_platform_lists(
    client: &NetworkClient,
    base_url: &str,
) -> crate::Result<Vec<PlatformListing>> {
    let mut all = Vec::new();
    for status in PlatformStatus::all() {
        all.extend(fetch_platform_list(client, base_url, status).await?);
    }
    Ok(all)
}

/// A fund as known at capture time.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FundEntry {
    /// Fund name.
    pub name: String,
    /// Fund type, if known.
    pub fund_type: Option<String>,
    /// Founder name, if known.
    pub founder: Option<String>,
    /// Whether the fund trades on TEFAS; `None` if unknown.
    pub on_tefas: Option<bool>,
    /// Platform status; `None` if unknown.
    pub platform_status: Option<PlatformStatus>,
    /// Date the status was set, `YYYY-MM-DD`, if known.
    pub since: Option<String>,
}

/// Every known fund at one point in time, keyed by code.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct FundRegistry {
    /// Capture time, RFC 3339 UTC.
    pub captured_at: String,
    /// Funds keyed by code.
    pub funds: BTreeMap<String, FundEntry>,
}

impl FundRegistry {
    /// Serialise to the `tefas-fund-registry/1` JSON format.
    pub fn to_json(&self) -> Value {
        let funds: serde_json::Map<String, Value> = self
            .funds
            .iter()
            .map(|(code, f)| {
                (
                    code.clone(),
                    json!({
                        "name": f.name,
                        "fund_type": f.fund_type,
                        "founder": f.founder,
                        "on_tefas": f.on_tefas,
                        "platform_status": f.platform_status.map(PlatformStatus::as_str),
                        "since": f.since,
                    }),
                )
            })
            .collect();
        json!({"format": "tefas-fund-registry/1", "captured_at": self.captured_at, "count": self.funds.len(), "funds": funds})
    }

    /// Parse the JSON format written by `to_json`; fails if there is no `funds` object.
    pub fn from_json(v: &Value) -> crate::Result<Self> {
        let funds = v
            .get("funds")
            .and_then(Value::as_object)
            .context("registry file has no `funds` object")?;
        let s = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).map(str::to_string);
        Ok(Self {
            captured_at: v
                .get("captured_at")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            funds: funds
                .iter()
                .map(|(code, f)| {
                    (
                        code.clone(),
                        FundEntry {
                            name: s(f, "name").unwrap_or_default(),
                            fund_type: s(f, "fund_type"),
                            founder: s(f, "founder"),
                            on_tefas: f.get("on_tefas").and_then(Value::as_bool),
                            platform_status: s(f, "platform_status")
                                .as_deref()
                                .and_then(PlatformStatus::parse),
                            since: s(f, "since"),
                        },
                    )
                })
                .collect(),
        })
    }

    /// Read a registry from the JSON file at `path`.
    pub fn load(path: &Path) -> crate::Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        Self::from_json(&serde_json::from_str(&text)?)
    }

    /// Write the registry as pretty JSON to `path`, creating parent directories.
    pub fn save(&self, path: &Path) -> crate::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_string_pretty(&self.to_json())?)
            .with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }
}

fn fund_returns_payload(fund_type: &str) -> Value {
    json!({"dil":"TR","fonTipi":fund_type,"kurucuKodu":null,"sfonTurKod":null,"fonTurAciklama":null,"islem":null,"fonTurKod":null,"fonGrubu":null,"donemGetiri1a":"1","donemGetiri3a":"1","donemGetiri6a":"1","donemGetiri1y":"1","donemGetiriyb":"1","donemGetiri3y":"1","donemGetiri5y":"1","basTarih":null,"bitTarih":null,"calismaTipi":2,"getiriOrani":"1"})
}

/// Capture every fund (all types, on TEFAS or not) with title and status.
///
/// Six requests: the fund-returns list for `YAT`, `EMK` and `BYF` (titles and
/// `tefasDurum`) plus the three platform lists (status and date).
pub async fn fetch_registry(client: &NetworkClient, base_url: &str) -> crate::Result<FundRegistry> {
    let mut funds: BTreeMap<String, FundEntry> = BTreeMap::new();
    for fund_type in ["YAT", "EMK", "BYF"] {
        let res = client
            .post_json_with_referer(
                &api_url(base_url, FUND_RETURNS),
                "https://www.tefas.gov.tr/tr/fon-getirileri",
                &fund_returns_payload(fund_type),
            )
            .await?;
        for row in res
            .get("resultList")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let code = str_field(row, &["fonKodu"]);
            if code.is_empty() {
                continue;
            }
            funds.insert(
                code,
                FundEntry {
                    name: str_field(row, &["fonUnvan"]),
                    fund_type: Some(fund_type.to_string()),
                    founder: None,
                    on_tefas: row.get("tefasDurum").and_then(Value::as_bool),
                    platform_status: None,
                    since: None,
                },
            );
        }
    }
    for listing in fetch_all_platform_lists(client, base_url).await? {
        let entry = funds
            .entry(listing.code.clone())
            .or_insert_with(|| FundEntry {
                name: listing.name.clone(),
                fund_type: None,
                founder: None,
                on_tefas: Some(true),
                platform_status: None,
                since: None,
            });
        if entry.name.is_empty() {
            entry.name = listing.name.clone();
        }
        entry.founder = Some(listing.founder.clone()).filter(|s| !s.is_empty());
        entry.platform_status = Some(listing.status);
        entry.since = listing.since.clone();
    }
    Ok(FundRegistry {
        captured_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        funds,
    })
}

/// A difference between two registry captures.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum FundChange {
    /// A fund appeared in the registry.
    Added {
        /// Fund code.
        code: String,
        /// Fund name.
        name: String,
    },
    /// A fund disappeared from the registry.
    Removed {
        /// Fund code.
        code: String,
        /// Fund name.
        name: String,
    },
    /// A fund changed its name.
    Renamed {
        /// Fund code.
        code: String,
        /// Previous name.
        old: String,
        /// New name.
        new: String,
    },
    /// The platform status changed.
    StatusChanged {
        /// Fund code.
        code: String,
        /// Fund name.
        name: String,
        /// Previous status.
        old: Option<PlatformStatus>,
        /// New status.
        new: Option<PlatformStatus>,
        /// Date the new status was set, `YYYY-MM-DD`.
        since: Option<String>,
    },
    /// Whether the fund trades on TEFAS changed.
    TefasChanged {
        /// Fund code.
        code: String,
        /// Fund name.
        name: String,
        /// Previous value.
        old: Option<bool>,
        /// New value.
        new: Option<bool>,
    },
    /// The founder changed.
    FounderChanged {
        /// Fund code.
        code: String,
        /// Fund name.
        name: String,
        /// Previous founder.
        old: Option<String>,
        /// New founder.
        new: Option<String>,
    },
}

impl FundChange {
    /// Code of the fund this change concerns.
    pub fn code(&self) -> &str {
        match self {
            Self::Added { code, .. }
            | Self::Removed { code, .. }
            | Self::Renamed { code, .. }
            | Self::StatusChanged { code, .. }
            | Self::TefasChanged { code, .. }
            | Self::FounderChanged { code, .. } => code,
        }
    }

    /// Stable identifier of the change kind, e.g. `added`, `status_changed`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Added { .. } => "added",
            Self::Removed { .. } => "removed",
            Self::Renamed { .. } => "renamed",
            Self::StatusChanged { .. } => "status_changed",
            Self::TefasChanged { .. } => "tefas_changed",
            Self::FounderChanged { .. } => "founder_changed",
        }
    }

    /// One-line Turkish description.
    pub fn describe(&self) -> String {
        let st =
            |s: &Option<PlatformStatus>| s.map(PlatformStatus::as_str).unwrap_or("-").to_string();
        match self {
            Self::Added { name, .. } => format!("yeni fon: {name}"),
            Self::Removed { name, .. } => format!("listeden çıktı: {name}"),
            Self::Renamed { old, new, .. } => format!("adı değişti: {old} -> {new}"),
            Self::StatusChanged {
                old, new, since, ..
            } => format!(
                "platform durumu: {} -> {}{}",
                st(old),
                st(new),
                since
                    .as_deref()
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default()
            ),
            Self::TefasChanged { old, new, .. } => format!(
                "TEFAS'ta işlem: {} -> {}",
                old.map_or("-".into(), |b| b.to_string()),
                new.map_or("-".into(), |b| b.to_string())
            ),
            Self::FounderChanged { old, new, .. } => format!(
                "kurucu: {} -> {}",
                old.as_deref().unwrap_or("-"),
                new.as_deref().unwrap_or("-")
            ),
        }
    }

    /// JSON object with `code`, `kind` and a Turkish `description`.
    pub fn to_json(&self) -> Value {
        json!({"code": self.code(), "kind": self.kind(), "description": self.describe()})
    }
}

/// Normalise a title for comparison: collapse whitespace, fold case.
fn same_title(a: &str, b: &str) -> bool {
    let n = |s: &str| fold(&s.split_whitespace().collect::<Vec<_>>().join(" "));
    n(a) == n(b)
}

/// Compare two captures. Titles that differ only in spacing/case are equal.
pub fn diff_registries(old: &FundRegistry, new: &FundRegistry) -> Vec<FundChange> {
    let mut out = Vec::new();
    for (code, n) in &new.funds {
        let Some(o) = old.funds.get(code) else {
            out.push(FundChange::Added {
                code: code.clone(),
                name: n.name.clone(),
            });
            continue;
        };
        if !o.name.is_empty() && !n.name.is_empty() && !same_title(&o.name, &n.name) {
            out.push(FundChange::Renamed {
                code: code.clone(),
                old: o.name.clone(),
                new: n.name.clone(),
            });
        }
        if o.platform_status != n.platform_status {
            out.push(FundChange::StatusChanged {
                code: code.clone(),
                name: n.name.clone(),
                old: o.platform_status,
                new: n.platform_status,
                since: n.since.clone(),
            });
        }
        if o.on_tefas.is_some() && n.on_tefas.is_some() && o.on_tefas != n.on_tefas {
            out.push(FundChange::TefasChanged {
                code: code.clone(),
                name: n.name.clone(),
                old: o.on_tefas,
                new: n.on_tefas,
            });
        }
        if o.founder.is_some()
            && n.founder.is_some()
            && !same_title(
                o.founder.as_deref().unwrap_or(""),
                n.founder.as_deref().unwrap_or(""),
            )
        {
            out.push(FundChange::FounderChanged {
                code: code.clone(),
                name: n.name.clone(),
                old: o.founder.clone(),
                new: n.founder.clone(),
            });
        }
    }
    for (code, o) in &old.funds {
        if !new.funds.contains_key(code) {
            out.push(FundChange::Removed {
                code: code.clone(),
                name: o.name.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trading_text_variants() {
        let s = parse_trading_text("TEFAS'ta işlem görüyor");
        assert_eq!(
            (s.on_tefas, s.buy_open, s.sell_open),
            (Some(true), Some(true), Some(true))
        );

        let s = parse_trading_text("Fon Alımına Kapalı, Fon Bozumuna Kapalı");
        assert_eq!(
            (s.on_tefas, s.buy_open, s.sell_open),
            (Some(true), Some(false), Some(false))
        );
        assert_eq!(s.summary(), "alım kapalı, satım kapalı");

        let s = parse_trading_text("Fon Alımına Kapalı, Fon Bozumuna Açık");
        assert_eq!((s.buy_open, s.sell_open), (Some(false), Some(true)));
        assert_eq!(s.summary(), "alım kapalı, satım açık");

        let s = parse_trading_text("FON ALIMINA AÇIK / SATIŞA KAPALI");
        assert_eq!((s.buy_open, s.sell_open), (Some(true), Some(false)));

        let s = parse_trading_text("TEFAS'ta işlem görmüyor");
        assert_eq!(
            (s.on_tefas, s.buy_open, s.sell_open),
            (Some(false), Some(false), Some(false))
        );

        let s = parse_trading_text("Tasfiye sürecinde - İşleme Kapalı");
        assert!(s.liquidation);
        assert_eq!(s.on_tefas, Some(false));

        let s = parse_trading_text("bilinmeyen metin");
        assert_eq!((s.on_tefas, s.buy_open, s.sell_open), (None, None, None));
    }

    #[test]
    fn platform_status_parsing() {
        assert_eq!(
            PlatformStatus::from_api_text("İŞLEME KAPALI"),
            Some(PlatformStatus::Closed)
        );
        assert_eq!(
            PlatformStatus::from_api_text("AKTİF"),
            Some(PlatformStatus::Active)
        );
        assert_eq!(
            PlatformStatus::from_api_text("PASİF"),
            Some(PlatformStatus::Passive)
        );
        assert_eq!(
            PlatformStatus::parse("kapali"),
            Some(PlatformStatus::Closed)
        );
        assert_eq!(
            PlatformStatus::parse("İşleme Kapalı"),
            Some(PlatformStatus::Closed)
        );
        assert_eq!(
            parse_tr_date("04/07/2025 10:20:36").as_deref(),
            Some("2025-07-04")
        );
    }

    fn entry(name: &str, status: Option<PlatformStatus>) -> FundEntry {
        FundEntry {
            name: name.into(),
            fund_type: Some("YAT".into()),
            founder: Some("X PORTFÖY".into()),
            on_tefas: Some(true),
            platform_status: status,
            since: None,
        }
    }

    #[test]
    fn registry_diff_detects_rename_status_add_remove() {
        let mut old = FundRegistry::default();
        old.funds.insert(
            "AAA".into(),
            entry("ESKİ AD FONU", Some(PlatformStatus::Active)),
        );
        old.funds
            .insert("BBB".into(), entry("B FONU", Some(PlatformStatus::Active)));
        old.funds.insert("DDD".into(), entry("D  fonu", None));
        let mut new = FundRegistry::default();
        new.funds.insert(
            "AAA".into(),
            entry("YENİ AD FONU", Some(PlatformStatus::Active)),
        );
        new.funds
            .insert("BBB".into(), entry("B FONU", Some(PlatformStatus::Closed)));
        new.funds
            .insert("CCC".into(), entry("C FONU", Some(PlatformStatus::Active)));
        new.funds.insert("DDD".into(), entry("D FONU", None));

        let kinds: Vec<(String, &str)> = diff_registries(&old, &new)
            .iter()
            .map(|c| (c.code().to_string(), c.kind()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("AAA".to_string(), "renamed"),
                ("BBB".to_string(), "status_changed"),
                ("CCC".to_string(), "added"),
            ]
        );

        old.funds.insert("ZZZ".into(), entry("Z FONU", None));
        assert!(
            diff_registries(&old, &new)
                .iter()
                .any(|c| c.kind() == "removed" && c.code() == "ZZZ")
        );
    }

    #[test]
    fn registry_json_roundtrip() {
        let mut r = FundRegistry {
            captured_at: "2026-12-06T00:00:00Z".into(),
            ..Default::default()
        };
        r.funds
            .insert("TLY".into(), entry("TERA", Some(PlatformStatus::Closed)));
        let back = FundRegistry::from_json(&r.to_json()).unwrap();
        assert_eq!(back, r);
    }
}
