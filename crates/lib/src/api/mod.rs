//! Service descriptor layer for TEFAS / Takasbank operations.
//!
//! This crate is intentionally network-agnostic: it defines **what** each
//! operation looks like (endpoint path, Referer, default payload, description)
//! without knowing **how** the request is executed.  The caller (e.g.
//! `tefas-cli`) is responsible for wiring in a `NetworkClient`.
//!
//! # Example
//!
//! ```
//! use tefas::api::Operation;
//!
//! let spec = Operation::FonBilgiGetir.spec();
//! println!("POST {}", spec.endpoint);
//! println!("Referer: {}", spec.referer);
//!
//! let payload = Operation::FonBilgiGetir.default_payload();
//! println!("{}", payload);
//! ```

// ── public re-exports ─────────────────────────────────────────────────────────

pub use fund_summary::{FundSummary, normalize_fund_summary_list};
pub use operation::{Operation, OperationOld, OperationSpec};
pub use typed_payloads::{DateRange, FundBilgiGetirPayload, FundFilter, FundProfilDtyGetirPayload};

// ── modules ───────────────────────────────────────────────────────────────────

mod operation {
    use serde_json::{Value, json};

    /// Generates a fieldless operation enum with its TEFAS wire name, an
    /// alias, `ALL`, `FromStr`/`Display` and (feature `clap`) `clap::ValueEnum`.
    macro_rules! named_enum {
        ($(#[$meta:meta])* $name:ident $($var:ident => $wire:literal, $alias:literal;)*) => {
            $(#[$meta])*
            #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
            #[non_exhaustive]
            pub enum $name {
                $(
                    #[doc = concat!("`", $wire, "`")]
                    $var,
                )*
            }

            impl $name {
                /// Every variant, in declaration order.
                pub const ALL: &'static [Self] = &[$(Self::$var),*];

                /// Operation name used by the TEFAS API, e.g. `fonBilgiGetir`.
                pub const fn name(self) -> &'static str {
                    match self {
                        $(Self::$var => $wire,)*
                    }
                }

                /// Accepted alternative spelling of [`Self::name`].
                pub const fn alias(self) -> &'static str {
                    match self {
                        $(Self::$var => $alias,)*
                    }
                }

                /// Looks up a variant by name or alias, ignoring ASCII case.
                pub fn from_name(name: &str) -> Option<Self> {
                    Self::ALL.iter().copied().find(|op| {
                        op.name().eq_ignore_ascii_case(name)
                            || op.alias().eq_ignore_ascii_case(name)
                    })
                }
            }

            impl std::fmt::Display for $name {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str(self.name())
                }
            }

            impl std::str::FromStr for $name {
                type Err = crate::Error;

                fn from_str(s: &str) -> Result<Self, Self::Err> {
                    Self::from_name(s).ok_or_else(|| {
                        crate::Error::InvalidInput(format!("unknown operation: {s}"))
                    })
                }
            }

            #[cfg(feature = "clap")]
            impl clap::ValueEnum for $name {
                fn value_variants<'a>() -> &'a [Self] {
                    Self::ALL
                }

                fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
                    Some(clap::builder::PossibleValue::new(self.name()).alias(self.alias()))
                }
            }
        };
    }

    /// Endpoint URL path and Referer header for a single Takasbank operation.
    #[derive(Debug, Clone, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct OperationSpec {
        /// API endpoint path (e.g. `/api/funds/fonBilgiGetir`) or a full URL
        /// for external services (e.g. `https://api.accessiblee.com/…`).
        pub endpoint: &'static str,
        /// HTTP Referer header value to send with the request.
        pub referer: &'static str,
    }

    named_enum! {
        /// All current Takasbank/TEFAS JSON API operations.
        ///
        /// The list mirrors the calls made by the tefas.gov.tr Next.js frontend
        /// (verified 2026-12-05). Use `tefas snapshot record/verify` to re-check
        /// that every endpoint still answers with the recorded response shape.
        ///
        /// Variants intentionally mirror the operation names used in the API so
        /// that mapping from CLI arguments is a straight one-to-one conversion.
        Operation
        DagilimSiraliGetirT => "dagilimSiraliGetirT", "dagilim-sirali-getir-t";
        DagilimSiraliGetirDosya => "dagilimSiraliGetirDosya", "dagilim-sirali-getir-dosya";
        FonAlSatEkranValorHesapla => "fonAlSatEkranValorHesapla", "fon-al-sat-ekran-valor-hesapla";
        FonBilgiGetir => "fonBilgiGetir", "fon-bilgi-getir";
        FonBuyuklukBazliBilgiGetir => "fonBuyuklukBazliBilgiGetir", "fon-buyukluk-bazli-bilgi-getir";
        FonDetayGetir => "fonDetayGetir", "fon-detay-getir";
        FonFiyatBilgiGetir => "fonFiyatBilgiGetir", "fon-fiyat-bilgi-getir";
        FonGetiriBazliBilgiGetir => "fonGetiriBazliBilgiGetir", "fon-getiri-bazli-bilgi-getir";
        FonGnlBlgSiraliGetir => "fonGnlBlgSiraliGetir", "fon-gnl-blg-sirali-getir";
        FonGnlBlgSiraliGetirDosya => "fonGnlBlgSiraliGetirDosya", "fon-gnl-blg-sirali-getir-dosya";
        FonGrupGetir => "fonGrupGetir", "fon-grup-getir";
        FonKurucuGetir => "fonKurucuGetir", "fon-kurucu-getir";
        FonProfilDtyGetir => "fonProfilDtyGetir", "fon-profil-dty-getir";
        FonTefasDuyuruGetir => "fonTefasDuyuruGetir", "fon-tefas-duyuru-getir";
        FonTipiGetir => "fonTipiGetir", "fon-tipi-getir";
        FonTurDnmGetiriGetir => "fonTurDnmGetiriGetir", "fon-tur-dnm-getiri-getir";
        FonTurGetir => "fonTurGetir", "fon-tur-getir";
        FonUnvanAra => "fonUnvanAra", "fon-unvan-ara";
        FonUnvanGetir => "fonUnvanGetir", "fon-unvan-getir";
        FonYonetimBazliBilgiGetir => "fonYonetimBazliBilgiGetir", "fon-yonetim-bazli-bilgi-getir";
        GetBanners => "getBanners", "get-banners";
        GetBefasFonTurBazliIslemHacmi => "getBefasFonTurBazliIslemHacmi", "get-befas-fon-tur-bazli-islem-hacmi";
        GetBefasFonTuruBazindaFonSayisi => "getBefasFonTuruBazindaFonSayisi", "get-befas-fon-turu-bazinda-fon-sayisi";
        GetBefasToplamIslemHacmi => "getBefasToplamIslemHacmi", "get-befas-toplam-islem-hacmi";
        GetBefasUyeBazliIslemHacmi => "getBefasUyeBazliIslemHacmi", "get-befas-uye-bazli-islem-hacmi";
        GetFplDovizList => "getFplDovizList", "get-fpl-doviz-list";
        GetFplFonBazliIslemHacmi => "getFplFonBazliIslemHacmi", "get-fpl-fon-bazli-islem-hacmi";
        GetFplFonList => "getFplFonList", "get-fpl-fon-list";
        GetFplFonTurBazliIslemHacmi => "getFplFonTurBazliIslemHacmi", "get-fpl-fon-tur-bazli-islem-hacmi";
        GetFplFonTuruBazindaFonSayisi => "getFplFonTuruBazindaFonSayisi", "get-fpl-fon-turu-bazinda-fon-sayisi";
        GetFplHaftaList => "getFplHaftaList", "get-fpl-hafta-list";
        GetFplIslemYapanKurumAdet => "getFplIslemYapanKurumAdet", "get-fpl-islem-yapan-kurum-adet";
        GetFplMkkStokBakiye => "getFplMkkStokBakiye", "get-fpl-mkk-stok-bakiye";
        GetFplToplamIslemHacmi => "getFplToplamIslemHacmi", "get-fpl-toplam-islem-hacmi";
        GetFplUyeBazliIslemHacmi => "getFplUyeBazliIslemHacmi", "get-fpl-uye-bazli-islem-hacmi";
        GetFplUyeTipiBazliIslemHacmi => "getFplUyeTipiBazliIslemHacmi", "get-fpl-uye-tipi-bazli-islem-hacmi";
        GetLogo => "getLogo", "get-logo";
        IsShowedPopup => "isShowedPopup", "is-showed-popup";
        Validate => "validate", "Validate";
    }

    impl Operation {
        /// Returns the endpoint path/URL and Referer for this operation.
        pub fn spec(self) -> OperationSpec {
            let (endpoint, referer) = match self {
                Self::DagilimSiraliGetirT => (
                    "/api/funds/dagilimSiraliGetirT",
                    "https://www.tefas.gov.tr/tr/girisim-sermayesi-fonlari?view=portfolioDistribution",
                ),
                Self::DagilimSiraliGetirDosya => (
                    "/api/funds/dagilimSiraliGetirDosya",
                    "https://www.tefas.gov.tr/tr/girisim-sermayesi-fonlari?view=portfolioDistribution",
                ),
                Self::FonAlSatEkranValorHesapla => (
                    "/api/funds/fonAlSatEkranValorHesapla",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::FonBilgiGetir => ("/api/funds/fonBilgiGetir", "https://www.tefas.gov.tr/tr"),
                Self::FonBuyuklukBazliBilgiGetir => (
                    "/api/funds/fonBuyuklukBazliBilgiGetir",
                    "https://www.tefas.gov.tr/tr/fon-getirileri?listingTab=size",
                ),
                Self::FonDetayGetir => ("/api/funds/fonDetayGetir", "https://www.tefas.gov.tr/tr"),
                Self::FonFiyatBilgiGetir => (
                    "/api/funds/fonFiyatBilgiGetir",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::FonGetiriBazliBilgiGetir => (
                    "/api/funds/fonGetiriBazliBilgiGetir",
                    "https://www.tefas.gov.tr/tr/fon-getirileri?listingTab=return",
                ),
                Self::FonGnlBlgSiraliGetir => (
                    "/api/funds/fonGnlBlgSiraliGetir",
                    "https://www.tefas.gov.tr/tr/fon-verileri",
                ),
                Self::FonGnlBlgSiraliGetirDosya => (
                    "/api/funds/fonGnlBlgSiraliGetirDosya",
                    "https://www.tefas.gov.tr/tr/fon-verileri",
                ),
                Self::FonGrupGetir => ("/api/funds/fonGrupGetir", "https://www.tefas.gov.tr/tr"),
                Self::FonTurGetir => ("/api/funds/fonTurGetir", "https://www.tefas.gov.tr/tr"),
                Self::GetFplFonTurBazliIslemHacmi => (
                    "/api/statistics/tefas/getFplFonTurBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr/tefas-fonlar",
                ),
                Self::GetFplUyeTipiBazliIslemHacmi => (
                    "/api/statistics/tefas/getFplUyeTipiBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr/tefas-uyeleri",
                ),
                Self::FonKurucuGetir => {
                    ("/api/funds/fonKurucuGetir", "https://www.tefas.gov.tr/tr")
                }
                Self::FonProfilDtyGetir => (
                    "/api/funds/fonProfilDtyGetir",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::FonTefasDuyuruGetir => (
                    "/api/announcements/fonTefasDuyuruGetir",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::FonTipiGetir => ("/api/funds/fonTipiGetir", "https://www.tefas.gov.tr/tr"),
                Self::FonTurDnmGetiriGetir => (
                    "/api/funds/fonTurDnmGetiriGetir",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::FonUnvanAra => ("/api/funds/fonUnvanAra", "https://www.tefas.gov.tr/tr"),
                Self::FonUnvanGetir => ("/api/funds/fonUnvanGetir", "https://www.tefas.gov.tr/tr"),
                Self::FonYonetimBazliBilgiGetir => (
                    "/api/funds/fonYonetimBazliBilgiGetir",
                    "https://www.tefas.gov.tr/tr/fon-getirileri?listingTab=management",
                ),
                Self::GetBanners => (
                    "/api/bannerSlider/banner/getBanners",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetBefasFonTurBazliIslemHacmi => (
                    "/api/statistics/befas/getBefasFonTurBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetBefasFonTuruBazindaFonSayisi => (
                    "/api/statistics/befas/getBefasFonTuruBazindaFonSayisi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetBefasToplamIslemHacmi => (
                    "/api/statistics/befas/getBefasToplamIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetBefasUyeBazliIslemHacmi => (
                    "/api/statistics/befas/getBefasUyeBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplDovizList => (
                    "/api/statistics/tefas/getFplDovizList/v2",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplFonBazliIslemHacmi => (
                    "/api/statistics/tefas/getFplFonBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplFonList => (
                    "/api/statistics/tefas/getFplFonList",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplFonTuruBazindaFonSayisi => (
                    "/api/statistics/tefas/getFplFonTuruBazindaFonSayisi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplHaftaList => (
                    "/api/statistics/tefas/getFplHaftaList",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplIslemYapanKurumAdet => (
                    "/api/statistics/tefas/getFplIslemYapanKurumAdet",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplMkkStokBakiye => (
                    "/api/statistics/tefas/getFplMkkStokBakiye",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplToplamIslemHacmi => (
                    "/api/statistics/tefas/getFplToplamIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetFplUyeBazliIslemHacmi => (
                    "/api/statistics/tefas/getFplUyeBazliIslemHacmi",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::GetLogo => ("/api/getLogo/logo/getLogo", "https://www.tefas.gov.tr/tr"),
                Self::IsShowedPopup => (
                    "/api/portal/popup/isShowedPopup",
                    "https://www.tefas.gov.tr/tr",
                ),
                Self::Validate => (
                    "https://api.accessiblee.com/widget/v1/validate",
                    "https://www.tefas.gov.tr/",
                ),
            };
            OperationSpec { endpoint, referer }
        }

        /// Returns the default JSON payload for this operation.
        ///
        /// Callers may mutate the returned `Value` to override individual fields
        /// before sending the request.
        pub fn default_payload(self) -> Value {
            use crate::api::dates;
            let today = dates::today_yyyymmdd();
            let last_business_day = dates::last_business_day_yyyymmdd();
            let month_ago = dates::days_ago_yyyymmdd(30);
            let (stat_year, stat_week) = dates::previous_iso_week();
            let (month_year, month) = dates::previous_month();
            match self {
                Self::DagilimSiraliGetirT | Self::DagilimSiraliGetirDosya => {
                    json!({"fonTipi":"GSYF","fonKodu":null,"aramaMetni":null,"fonTurKod":null,"fonGrubu":null,"sfonTurKod":null,"basTarih":last_business_day,"bitTarih":last_business_day,"basSira":1,"bitSira":25,"fonTurAciklama":null,"dil":"TR","kurucuKod":null,"sFonTurKod":null,"fonUnvanTip":null})
                }
                Self::FonAlSatEkranValorHesapla => {
                    json!({"islemTip":"A","fonKodu":"TLY","paraBirimi":"TL"})
                }
                Self::FonBilgiGetir => json!({"dil":"TR","fonKodu":"TLY"}),
                Self::FonBuyuklukBazliBilgiGetir => {
                    json!({"dil":"TR","fonTipi":"BYF","kurucuKodu":null,"sfonTurKod":null,"fonTurAciklama":null,"islem":null,"fonTurKod":null,"fonGrubu":null,"basTarih":month_ago,"bitTarih":today,"calismaTipi":1})
                }
                Self::FonDetayGetir => json!({"fonTipi":"BYF","dil":"TR"}),
                Self::FonFiyatBilgiGetir => json!({"fonKodu":"TLY","dil":"TR","periyod":12}),
                Self::FonGetiriBazliBilgiGetir => {
                    json!({"dil":"TR","fonTipi":"YAT","kurucuKodu":null,"sfonTurKod":null,"fonTurAciklama":null,"islem":1,"fonTurKod":null,"fonGrubu":null,"donemGetiri1a":"1","donemGetiri3a":"1","donemGetiri6a":"1","donemGetiri1y":"1","donemGetiriyb":"1","donemGetiri3y":"1","donemGetiri5y":"1","basTarih":null,"bitTarih":null,"calismaTipi":2,"getiriOrani":"1"})
                }
                Self::FonGnlBlgSiraliGetir | Self::FonGnlBlgSiraliGetirDosya => {
                    json!({"fonTipi":"YAT","fonKodu":null,"aramaMetni":null,"fonTurKod":null,"fonGrubu":null,"sfonTurKod":null,"basTarih":last_business_day,"bitTarih":last_business_day,"basSira":1,"bitSira":25,"fonTurAciklama":null,"dil":"TR","kurucuKod":null})
                }
                Self::FonGrupGetir => json!({"dil":"TR"}),
                Self::FonKurucuGetir => json!({"fonTipi":"YAT","dil":"TR"}),
                Self::FonProfilDtyGetir => json!({"dil":"TR","fonKodu":"TLY","periyod":"12"}),
                Self::FonTefasDuyuruGetir => json!({"dil":"TR"}),
                Self::FonTipiGetir => json!({"fonKodu":"TLY"}),
                Self::FonTurDnmGetiriGetir => json!({"dil":"TR","donem":13}),
                Self::FonTurGetir => json!({"dil":"TR","flag":1}),
                Self::FonUnvanAra => json!({"dil":"TR","aramaMetni":"","fonTip":null}),
                Self::FonUnvanGetir => json!({"tur":"YAT","dil":"TR"}),
                Self::FonYonetimBazliBilgiGetir => {
                    json!({"dil":"TR","fonTipi":"BYF","kurucuKodu":null,"sfonTurKod":null,"fonTurAciklama":null,"islem":null,"fonTurKod":null,"fonGrubu":null,"basTarih":null,"bitTarih":null,"calismaTipi":null})
                }
                Self::GetBanners => json!({"dil":"TR","cacheTTL":3000}),
                Self::GetBefasFonTurBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetBefasFonTuruBazindaFonSayisi => {
                    json!({"yil":stat_year,"ay":null,"hafta":null,"dil":"TR"})
                }
                Self::GetBefasToplamIslemHacmi => {
                    json!({"basYil":stat_year,"basAy":null,"basHafta":"01","bitYil":stat_year,"bitAy":null,"bitHafta":stat_week,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetBefasUyeBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"paraBirimi":"TL","raporTuru":"DEGER","dil":"TR"})
                }
                Self::GetFplDovizList => json!({"fonKodu":"","dil":"TR"}),
                Self::GetFplFonBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"dil":"TR"})
                }
                Self::GetFplFonList => json!({"durum": "1", "dil": "TR"}),
                Self::GetFplFonTurBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetFplFonTuruBazindaFonSayisi => {
                    json!({"yil":month_year,"ay":month,"dil":"TR"})
                }
                Self::GetFplHaftaList => json!({"yil":month_year,"ay":month,"dil":"TR"}),
                Self::GetFplIslemYapanKurumAdet => {
                    json!({"yil":month_year,"ay":month,"dil":"TR"})
                }
                Self::GetFplMkkStokBakiye => {
                    let (y, m) = dates::months_ago_numeric(2);
                    json!({"yil":y,"ay":m,"fonTuru":"YAT","uye":null,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetFplToplamIslemHacmi => {
                    json!({"basYil":stat_year,"basAy":null,"basHafta":"01","bitYil":stat_year,"bitAy":null,"bitHafta":stat_week,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetFplUyeBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"dil":"TR"})
                }
                Self::GetFplUyeTipiBazliIslemHacmi => {
                    json!({"yil":stat_year,"hafta":stat_week,"paraBirimi":"TL","dil":"TR"})
                }
                Self::GetLogo => json!({"memberCodes":[]}),
                Self::IsShowedPopup => json!({}),
                Self::Validate => {
                    json!({"accountId":"8c51eab4-c14c-46f8-a988-5b7e77b2d567","originDomain":"www.tefas.gov.tr","fullPageUrl":"https://www.tefas.gov.tr/tr","referrer":""})
                }
            }
        }

        /// Returns a typed payload when a struct model exists for this operation.
        ///
        /// This keeps backward compatibility with `default_payload()` while
        /// allowing compile-time field safety for common requests.
        pub fn default_payload_typed(self) -> Option<Value> {
            match self {
                Self::FonBilgiGetir => serde_json::to_value(
                    crate::api::typed_payloads::FundBilgiGetirPayload::default(),
                )
                .ok(),
                Self::FonProfilDtyGetir => serde_json::to_value(
                    crate::api::typed_payloads::FundProfilDtyGetirPayload::default(),
                )
                .ok(),
                Self::FonGetiriBazliBilgiGetir => {
                    serde_json::to_value(crate::api::typed_payloads::FundFilter::default()).ok()
                }
                _ => None,
            }
        }

        /// Returns a short English description for `--help` displays.
        pub fn description(self) -> &'static str {
            match self {
                Self::DagilimSiraliGetirT => "Portfolio distribution list by fund type",
                Self::DagilimSiraliGetirDosya => {
                    "Portfolio distribution list, full export (no paging)"
                }
                Self::FonAlSatEkranValorHesapla => {
                    "Buy/sell settlement (valor) date calculator for a fund"
                }
                Self::FonBilgiGetir => "General fund list/information",
                Self::FonBuyuklukBazliBilgiGetir => "Fund sizes filtered by criteria",
                Self::FonDetayGetir => "Fund detail metadata",
                Self::FonFiyatBilgiGetir => "Fund price/time series info",
                Self::FonGetiriBazliBilgiGetir => "Fund returns filtered by periods",
                Self::FonGnlBlgSiraliGetir => "Sorted general fund information",
                Self::FonGnlBlgSiraliGetirDosya => {
                    "Sorted general fund information, full export (no paging)"
                }
                Self::FonGrupGetir => "Fund group list",
                Self::FonTurGetir => "Umbrella fund type list",
                Self::GetFplFonTurBazliIslemHacmi => "FPL volume by fund type",
                Self::GetFplUyeTipiBazliIslemHacmi => "FPL volume by member type",
                Self::FonKurucuGetir => "Fund founders/providers list",
                Self::FonProfilDtyGetir => "Detailed profile and portfolio breakdown",
                Self::FonTefasDuyuruGetir => "TEFAS announcements",
                Self::FonTipiGetir => "Fund type list",
                Self::FonTurDnmGetiriGetir => "Periodic return by fund class",
                Self::FonUnvanAra => "Search funds by name/title",
                Self::FonUnvanGetir => "Fund title list by type",
                Self::FonYonetimBazliBilgiGetir => "Management-based fund metrics",
                Self::GetBanners => "Homepage banner payload",
                Self::GetBefasFonTurBazliIslemHacmi => "BEFAS volume by fund type",
                Self::GetBefasFonTuruBazindaFonSayisi => "BEFAS fund counts by type",
                Self::GetBefasToplamIslemHacmi => "BEFAS total trading volume",
                Self::GetBefasUyeBazliIslemHacmi => "BEFAS member-based volume",
                Self::GetFplDovizList => "FPL currency list",
                Self::GetFplFonBazliIslemHacmi => "FPL volume by fund",
                Self::GetFplFonList => {
                    "FPL fund list by status (durum: 1 aktif, 2 isleme kapali, 0 pasif)"
                }
                Self::GetFplFonTuruBazindaFonSayisi => "FPL fund counts by type",
                Self::GetFplHaftaList => "FPL week list",
                Self::GetFplIslemYapanKurumAdet => "FPL active institution count",
                Self::GetFplMkkStokBakiye => "FPL MKK stock balances",
                Self::GetFplToplamIslemHacmi => "FPL total trading volume",
                Self::GetFplUyeBazliIslemHacmi => "FPL member-based volume",
                Self::GetLogo => "Institution logos (base64 images)",
                Self::IsShowedPopup => "Popup visibility state",
                Self::Validate => "Accessiblee widget validation",
            }
        }
    }

    named_enum! {
        /// All 8 legacy ASMX / DB operations.
        ///
        /// Retired: since the site moved to Next.js these answer 404 (`/api/DB/*`)
        /// or redirect to the new pages (`*.aspx`). Kept only so old scripts
        /// still parse; use [`Operation`] instead.
        OperationOld
        BindChartData => "bindChartData", "BindChartData";
        BindComparisonFundReturns => "bindComparisonFundReturns", "BindComparisonFundReturns";
        BindComparisonFundSizes => "bindComparisonFundSizes", "BindComparisonFundSizes";
        BindComparisonManagementFees => "bindComparisonManagementFees", "BindComparisonManagementFees";
        BindHistoryAllocation => "bindHistoryAllocation", "BindHistoryAllocation";
        BindHistoryInfo => "bindHistoryInfo", "BindHistoryInfo";
        GetAllFundAnalyzeData => "getAllFundAnalyzeData", "GetAllFundAnalyzeData";
        GetAllFunds => "getAllFunds", "GetAllFunds";
    }

    impl OperationOld {
        /// Returns the endpoint path and Referer for this legacy operation.
        pub fn spec(self) -> OperationSpec {
            let (endpoint, referer) = match self {
                Self::BindChartData => (
                    "/Default.aspx/BindChartData",
                    "https://www.tefas.gov.tr/Default.aspx",
                ),
                Self::BindComparisonFundReturns => (
                    "/api/DB/BindComparisonFundReturns",
                    "https://www.tefas.gov.tr/FonKarsilastirma.aspx",
                ),
                Self::BindComparisonFundSizes => (
                    "/api/DB/BindComparisonFundSizes",
                    "https://www.tefas.gov.tr/FonKarsilastirma.aspx",
                ),
                Self::BindComparisonManagementFees => (
                    "/api/DB/BindComparisonManagementFees",
                    "https://www.tefas.gov.tr/FonKarsilastirma.aspx",
                ),
                Self::BindHistoryAllocation => (
                    "/api/DB/BindHistoryAllocation",
                    "https://www.tefas.gov.tr/TarihselVeriler.aspx",
                ),
                Self::BindHistoryInfo => (
                    "/api/DB/BindHistoryInfo",
                    "https://www.tefas.gov.tr/TarihselVeriler.aspx",
                ),
                Self::GetAllFundAnalyzeData => (
                    "/api/DB/GetAllFundAnalyzeData",
                    "https://www.tefas.gov.tr/FonAnaliz.aspx",
                ),
                Self::GetAllFunds => (
                    "/Service.asmx/GetAllFunds",
                    "https://www.tefas.gov.tr/FonAnaliz.aspx?FonKod=TLY",
                ),
            };
            OperationSpec { endpoint, referer }
        }

        /// Returns the default JSON payload for this legacy operation.
        pub fn default_payload(self) -> Value {
            match self {
                Self::BindChartData => json!({"period": 1}),
                Self::BindComparisonFundReturns => {
                    json!({"calismatipi":2,"fontip":"YAT","sfontur":"","kurucukod":"","fongrup":"","bastarih":"Başlangıç","bittarih":"Bitiş","fonturkod":"","fonunvantip":"","strperiod":"1,1,1,1,1,1,1","islemdurum":"1"})
                }
                Self::BindComparisonFundSizes => {
                    json!({"calismatipi":2,"fontip":"YAT","sfontur":"","kurucukod":"","fongrup":"","bastarih":"01.01.2024","bittarih":"31.01.2024","fonturkod":"","fonunvantip":"","strperiod":"1,1,1,1,1,1,1","islemdurum":"1"})
                }
                Self::BindComparisonManagementFees => {
                    json!({"calismatipi":2,"fontip":"YAT","sfontur":"","kurucukod":"","fongrup":"","bastarih":"Başlangıç","bittarih":"Bitiş","fonturkod":"","fonunvantip":"","strperiod":"1,1,1,1,1,1,1","islemdurum":"1"})
                }
                Self::BindHistoryAllocation => {
                    json!({"fontip":"ALL","bastarih":"2023-01-01","bittarih":"2023-01-31","fonkod":"AFA"})
                }
                Self::BindHistoryInfo => {
                    json!({"fontip":"ALL","bastarih":"2023-01-01","bittarih":"2023-01-31","fonkod":"AFA"})
                }
                Self::GetAllFundAnalyzeData => {
                    json!({"fonTip":"YAT","fonKod":"TLY","bastarih":"01.01.2026","bittarih":"31.01.2026"})
                }
                Self::GetAllFunds => json!({"prefixText":"","count":20,"contextKey":null}),
            }
        }

        /// Returns a short English description for `--help` displays.
        pub fn description(self) -> &'static str {
            match self {
                Self::BindChartData => "[retired] Legacy chart data binding endpoint",
                Self::BindComparisonFundReturns => "[retired] Legacy fund return comparison",
                Self::BindComparisonFundSizes => "[retired] Legacy fund size comparison",
                Self::BindComparisonManagementFees => "[retired] Legacy management fee comparison",
                Self::BindHistoryAllocation => "[retired] Legacy history allocation endpoint",
                Self::BindHistoryInfo => "[retired] Legacy history info endpoint",
                Self::GetAllFundAnalyzeData => "[retired] Legacy all-fund analysis data",
                Self::GetAllFunds => "[retired] Legacy ASMX get-all-funds service",
            }
        }
    }
}

mod fund_summary {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    #[derive(Debug, Clone, Serialize, Deserialize, Default)]
    #[non_exhaustive]
    /// Short summary of a fund: its name and code.
    pub struct FundSummary {
        /// Fund title (`fonUnvan` or `unvan`), if present.
        pub fund_name: Option<String>,
        /// Fund code (`fonKodu` or `fonKod`), if present.
        pub fund_code: Option<String>,
    }

    impl FundSummary {
        /// Formats the summary as `name (code)`, using empty strings for missing values.
        pub fn human_line(&self) -> String {
            let name = self.fund_name.as_deref().unwrap_or("");
            let code = self.fund_code.as_deref().unwrap_or("");
            format!("{name} ({code})")
        }
    }

    fn to_summary(item: &Value) -> FundSummary {
        let fund_name = item
            .get("fonUnvan")
            .or_else(|| item.get("unvan"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let fund_code = item
            .get("fonKodu")
            .or_else(|| item.get("fonKod"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        FundSummary {
            fund_name,
            fund_code,
        }
    }

    /// Normalizes a raw TEFAS response (`resultList`, `data`, or the value itself) into fund summaries; null yields an empty list.
    pub fn normalize_fund_summary_list(raw: &Value) -> Vec<FundSummary> {
        let source = raw
            .get("resultList")
            .or_else(|| raw.get("data"))
            .unwrap_or(raw);

        match source {
            Value::Array(items) => items.iter().map(to_summary).collect(),
            Value::Null => Vec::new(),
            other => vec![to_summary(other)],
        }
    }
}

mod typed_payloads {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Serialize, Deserialize, Default)]
    #[non_exhaustive]
    /// Start and end dates of a query range.
    pub struct DateRange {
        #[serde(rename = "basTarih")]
        /// Start date (`basTarih`); `None` leaves it unset.
        pub bas_tarih: Option<String>,
        #[serde(rename = "bitTarih")]
        /// End date (`bitTarih`); `None` leaves it unset.
        pub bit_tarih: Option<String>,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    /// Payload for the fund information (`fonBilgiGetir`) request.
    pub struct FundBilgiGetirPayload {
        #[serde(rename = "dil")]
        /// Language code (`dil`), e.g. `TR`.
        pub dil: String,
        #[serde(rename = "fonKodu")]
        /// Fund code (`fonKodu`), e.g. `TLY`.
        pub fon_kodu: String,
    }

    impl Default for FundBilgiGetirPayload {
        fn default() -> Self {
            Self {
                dil: "TR".to_string(),
                fon_kodu: "TLY".to_string(),
            }
        }
    }

    /// Payload for `fonProfilDtyGetir`. The site sends `dil`, `fonKodu` and
    /// `periyod`; the comparison-fund keys (`kf1kod`..`kf5kod`) are optional.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    pub struct FundProfilDtyGetirPayload {
        #[serde(rename = "fonKodu")]
        /// Fund code (`fonKodu`).
        pub fon_kodu: String,
        #[serde(rename = "dil")]
        /// Language code (`dil`), e.g. `TR`.
        pub dil: String,
        #[serde(rename = "periyod")]
        /// Period in months (`periyod`), e.g. `12`.
        pub periyod: String,
        #[serde(rename = "kf1kod", default, skip_serializing_if = "Option::is_none")]
        /// First comparison fund code (`kf1kod`); omitted when `None`.
        pub kf1_kod: Option<String>,
        #[serde(rename = "kf2kod", default, skip_serializing_if = "Option::is_none")]
        /// Second comparison fund code (`kf2kod`); omitted when `None`.
        pub kf2_kod: Option<String>,
        #[serde(rename = "kf3kod", default, skip_serializing_if = "Option::is_none")]
        /// Third comparison fund code (`kf3kod`); omitted when `None`.
        pub kf3_kod: Option<String>,
        #[serde(rename = "kf4kod", default, skip_serializing_if = "Option::is_none")]
        /// Fourth comparison fund code (`kf4kod`); omitted when `None`.
        pub kf4_kod: Option<String>,
        #[serde(rename = "kf5kod", default, skip_serializing_if = "Option::is_none")]
        /// Fifth comparison fund code (`kf5kod`); omitted when `None`.
        pub kf5_kod: Option<String>,
    }

    impl Default for FundProfilDtyGetirPayload {
        fn default() -> Self {
            Self {
                fon_kodu: "TLY".to_string(),
                dil: "TR".to_string(),
                periyod: "12".to_string(),
                kf1_kod: None,
                kf2_kod: None,
                kf3_kod: None,
                kf4_kod: None,
                kf5_kod: None,
            }
        }
    }

    /// Payload for `fonGetiriBazliBilgiGetir` (fund returns listing).
    ///
    /// Field names follow the current tefas.gov.tr frontend: the older
    /// `donem1a`/`donem3a`/... keys are ignored by the server and make it
    /// return `resultList: null`.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[non_exhaustive]
    pub struct FundFilter {
        #[serde(rename = "dil")]
        /// Language code (`dil`), e.g. `TR`.
        pub dil: String,
        #[serde(rename = "fonTipi")]
        /// Fund type (`fonTipi`), e.g. `YAT` for investment funds.
        pub fon_tipi: String,
        #[serde(rename = "kurucuKodu")]
        /// Founder (fund management company) code (`kurucuKodu`); `None` means no filter.
        pub kurucu_kodu: Option<String>,
        #[serde(rename = "sfonTurKod")]
        /// Fund sub-type code (`sfonTurKod`); `None` means no filter.
        pub sfon_tur_kod: Option<String>,
        #[serde(rename = "fonTurAciklama")]
        /// Fund type description (`fonTurAciklama`); `None` means no filter.
        pub fon_tur_aciklama: Option<String>,
        #[serde(rename = "islem")]
        /// Transaction status filter (`islem`); `None` means no filter.
        pub islem: Option<i32>,
        #[serde(rename = "fonTurKod")]
        /// Fund type code (`fonTurKod`); `None` means no filter.
        pub fon_tur_kod: Option<String>,
        #[serde(rename = "fonGrubu")]
        /// Fund group (`fonGrubu`); `None` means no filter.
        pub fon_grubu: Option<String>,
        #[serde(rename = "donemGetiri1a")]
        /// Request 1-month return (`donemGetiri1a`); `"1"` enables it.
        pub donem_1a: Option<String>,
        #[serde(rename = "donemGetiri3a")]
        /// Request 3-month return (`donemGetiri3a`); `"1"` enables it.
        pub donem_3a: Option<String>,
        #[serde(rename = "donemGetiri6a")]
        /// Request 6-month return (`donemGetiri6a`); `"1"` enables it.
        pub donem_6a: Option<String>,
        #[serde(rename = "donemGetiri1y")]
        /// Request 1-year return (`donemGetiri1y`); `"1"` enables it.
        pub donem_1y: Option<String>,
        #[serde(rename = "donemGetiriyb")]
        /// Request year-to-date return (`donemGetiriyb`); `"1"` enables it.
        pub donem_yb: Option<String>,
        #[serde(rename = "donemGetiri3y")]
        /// Request 3-year return (`donemGetiri3y`); `"1"` enables it.
        pub donem_3y: Option<String>,
        #[serde(rename = "donemGetiri5y")]
        /// Request 5-year return (`donemGetiri5y`); `"1"` enables it.
        pub donem_5y: Option<String>,
        #[serde(flatten)]
        /// Start and end dates (`basTarih`, `bitTarih`), flattened into the payload.
        pub date_range: DateRange,
        #[serde(rename = "calismaTipi")]
        /// Working type (`calismaTipi`); `None` leaves it unset.
        pub calisma_tipi: Option<i32>,
        #[serde(rename = "getiriOrani")]
        /// Return rate filter (`getiriOrani`); `None` means no filter.
        pub getiri_orani: Option<String>,
    }

    impl Default for FundFilter {
        fn default() -> Self {
            let on = || Some("1".to_string());
            Self {
                dil: "TR".to_string(),
                fon_tipi: "YAT".to_string(),
                kurucu_kodu: None,
                sfon_tur_kod: None,
                fon_tur_aciklama: None,
                islem: Some(1),
                fon_tur_kod: None,
                fon_grubu: None,
                donem_1a: on(),
                donem_3a: on(),
                donem_6a: on(),
                donem_1y: on(),
                donem_yb: on(),
                donem_3y: on(),
                donem_5y: on(),
                date_range: DateRange::default(),
                calisma_tipi: Some(2),
                getiri_orani: on(),
            }
        }
    }
}

mod dates {
    //! Date helpers so default payloads always point at data that exists
    //! (stats endpoints return `data: null` for empty or future periods).
    use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};

    fn today() -> NaiveDate {
        Local::now().date_naive()
    }

    pub fn today_yyyymmdd() -> String {
        today().format("%Y%m%d").to_string()
    }

    pub fn days_ago_yyyymmdd(days: i64) -> String {
        (today() - Duration::days(days))
            .format("%Y%m%d")
            .to_string()
    }

    /// Most recent weekday strictly before today (prices are published T+1).
    pub fn last_business_day_yyyymmdd() -> String {
        last_business_day_before(today())
            .format("%Y%m%d")
            .to_string()
    }

    pub(crate) fn last_business_day_before(day: NaiveDate) -> NaiveDate {
        let mut d = day - Duration::days(1);
        while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            d -= Duration::days(1);
        }
        d
    }

    /// ISO year and zero-padded week number of the last fully completed week.
    pub fn previous_iso_week() -> (String, String) {
        previous_iso_week_of(today())
    }

    pub(crate) fn previous_iso_week_of(day: NaiveDate) -> (String, String) {
        let w = (day - Duration::days(7)).iso_week();
        (w.year().to_string(), format!("{:02}", w.week()))
    }

    /// Year and zero-padded month of the previous calendar month.
    pub fn previous_month() -> (String, String) {
        previous_month_of(today())
    }

    pub(crate) fn previous_month_of(day: NaiveDate) -> (String, String) {
        let (y, m) = months_ago_of(day, 1);
        (y.to_string(), format!("{m:02}"))
    }

    pub fn months_ago_numeric(n: u32) -> (i32, u32) {
        months_ago_of(today(), n)
    }

    pub(crate) fn months_ago_of(day: NaiveDate, n: u32) -> (i32, u32) {
        // month0() is 0..=11; an absurd `n` saturates instead of wrapping.
        let month0 = i32::try_from(day.month0()).unwrap_or(0);
        let total = (day.year() * 12 + month0).saturating_sub(i32::try_from(n).unwrap_or(i32::MAX));
        (total.div_euclid(12), total.rem_euclid(12) as u32 + 1)
    }
}

#[cfg(test)]
mod tests;
