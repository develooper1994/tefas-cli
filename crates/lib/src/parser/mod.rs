/// Parser for the TEFAS fund detail page.
pub mod fund_page;

/// Whole part of `v` as `i64`. Saturates at the `i64` bounds and maps NaN to
/// 0 (Rust's float-to-int `as` semantics), which is what every caller wants
/// for numbers scraped from a page or API.
pub(crate) fn trunc_i64(v: f64) -> i64 {
    #[expect(clippy::cast_possible_truncation, reason = "saturating by design")]
    let n = v.trunc() as i64;
    n
}

pub use fund_page::{FundPageMeta, FundPageOutput, parse_document_typed};

use serde_json::Value;

/// Trait for common TEFAS page operations.
pub trait TefasPage {
    /// Type produced by [`TefasPage::parse`].
    type Output;

    /// The URL pattern for this page.
    fn url(base_url: &str, code: &str) -> String;

    /// Validate if the HTML content is a valid response (not WAF blocked or error page).
    fn validate(html: &str) -> bool;

    /// Parse the HTML content into the designated output type.
    fn parse(html: &str) -> Self::Output;
}

/// The fund detail page (`fon-analiz-sayfasi`).
pub struct FundPage;

impl TefasPage for FundPage {
    type Output = (Value, Value);

    fn url(base_url: &str, code: &str) -> String {
        format!("{base_url}/tr/fon-analiz-sayfasi?fonkod={code}")
    }

    fn validate(html: &str) -> bool {
        !fund_page::contains_failureconfig(html)
    }

    fn parse(html: &str) -> Self::Output {
        fund_page::parse_document(html)
    }
}

#[cfg(test)]
mod tests {
    use super::{FundPage, TefasPage, trunc_i64};

    #[test]
    fn trunc_i64_truncates_toward_zero_and_saturates() {
        assert_eq!(trunc_i64(3.9), 3);
        assert_eq!(trunc_i64(-3.9), -3);
        assert_eq!(trunc_i64(1_234_567.0), 1_234_567);
        assert_eq!(trunc_i64(f64::NAN), 0);
        assert_eq!(trunc_i64(1e30), i64::MAX);
        assert_eq!(trunc_i64(-1e30), i64::MIN);
    }

    #[test]
    fn fund_page_url() {
        assert_eq!(
            FundPage::url("https://www.tefas.gov.tr", "AAK"),
            "https://www.tefas.gov.tr/tr/fon-analiz-sayfasi?fonkod=AAK"
        );
    }
}
