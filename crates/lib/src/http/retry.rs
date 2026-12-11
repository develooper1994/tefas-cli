//! Retry policy helpers for the TEFAS HTTP client.

/// Returns `true` when a request should be retried based on its HTTP status.
///
/// Retries on:
/// - No status available (network-level error, `None`).
/// - `408 Request Timeout` and `429 Too Many Requests`.
/// - Any `5xx` server-error response.
pub(super) fn should_retry(status: Option<u16>) -> bool {
    match status {
        Some(code) => code == 408 || code == 429 || code >= 500,
        None => true,
    }
}

pub(super) fn next_backoff_ms(
    current_backoff_ms: u64,
    status: Option<u16>,
    waf_challenge: bool,
) -> u64 {
    let base = current_backoff_ms.max(1);
    // Rate limits and WAF challenges typically need a stronger slowdown than generic retries.
    let factor = if waf_challenge || status == Some(429) {
        3
    } else {
        2
    };
    base.saturating_mul(factor)
}

pub(super) fn classify_failure(status: Option<u16>, waf_challenge: bool) -> &'static str {
    if waf_challenge {
        "waf_challenge"
    } else {
        match status {
            Some(429) => "rate_limited",
            Some(408) => "timeout",
            Some(code) if code >= 500 => "server_error",
            Some(401 | 403) => "blocked_or_unauthorized",
            Some(400..=499) => "client_error",
            Some(_) => "http_error",
            None => "network_error",
        }
    }
}

pub(super) fn failure_hint(url: &str, status: Option<u16>, waf_challenge: bool) -> String {
    let class = classify_failure(status, waf_challenge);
    match class {
        "waf_challenge" => format!(
            "request blocked by WAF challenge for {url} (e.g. Request Rejected/TSPD). Try lower network concurrency, stronger impersonation profile, and higher retry backoff"
        ),
        "rate_limited" => format!(
            "request rate-limited for {url} (HTTP 429). Try lower network concurrency and increase retry backoff"
        ),
        "timeout" => format!(
            "request timed out for {url} (HTTP 408). Retry with higher timeout or lower concurrency"
        ),
        "server_error" => format!("server-side transient error for {url} (HTTP 5xx)"),
        "blocked_or_unauthorized" => format!(
            "request rejected or unauthorized for {} (HTTP {}). Check auth headers, referer, and WAF constraints",
            url,
            status.unwrap_or_default()
        ),
        "client_error" => format!(
            "request failed for {} (HTTP {}). Check payload and endpoint contract",
            url,
            status.unwrap_or_default()
        ),
        _ => format!("request failed for {url}"),
    }
}

/// Extract the HTTP status code from an `anyhow::Error` wrapping either a
/// [`crate::Error::Http`] or a `reqwest::Error`.
#[allow(dead_code)]
pub(super) fn extract_status(err: &anyhow::Error) -> Option<u16> {
    err.downcast_ref::<crate::Error>()
        .and_then(crate::Error::status)
        .or_else(|| {
            err.downcast_ref::<reqwest::Error>()
                .and_then(|e| e.status().map(|s| s.as_u16()))
        })
}

#[cfg(test)]
mod tests {
    use super::{classify_failure, extract_status, failure_hint, next_backoff_ms, should_retry};

    #[test]
    fn next_backoff_stronger_for_rate_limit_and_waf() {
        assert_eq!(next_backoff_ms(400, Some(429), false), 1200);
        assert_eq!(next_backoff_ms(400, None, true), 1200);
        assert_eq!(next_backoff_ms(400, Some(500), false), 800);
    }

    #[test]
    fn classify_failure_variants() {
        assert_eq!(classify_failure(Some(429), false), "rate_limited");
        assert_eq!(
            classify_failure(Some(403), false),
            "blocked_or_unauthorized"
        );
        assert_eq!(classify_failure(None, false), "network_error");
        assert_eq!(classify_failure(None, true), "waf_challenge");
    }

    #[test]
    fn failure_hint_mentions_waf_and_429() {
        let waf = failure_hint("https://example.invalid", None, true);
        assert!(waf.contains("WAF"));
        let limited = failure_hint("https://example.invalid", Some(429), false);
        assert!(limited.contains("HTTP 429"));
    }

    #[test]
    fn should_retry_boundaries() {
        assert!(should_retry(None), "network errors are retried");
        for code in [408, 429, 500, 503, 599] {
            assert!(should_retry(Some(code)), "{code} should be retried");
        }
        for code in [200, 302, 400, 401, 403, 404, 407, 409, 428, 430, 499] {
            assert!(!should_retry(Some(code)), "{code} should not be retried");
        }
    }

    #[test]
    fn should_retry_agrees_with_error_is_transient() {
        for status in 100..=599 {
            let err = crate::Error::Http {
                status,
                url: "u".into(),
            };
            assert_eq!(
                should_retry(Some(status)),
                err.is_transient(),
                "retry policy and Error::is_transient disagree on {status}"
            );
        }
    }

    #[test]
    fn classify_failure_every_class() {
        assert_eq!(classify_failure(Some(408), false), "timeout");
        assert_eq!(classify_failure(Some(500), false), "server_error");
        assert_eq!(classify_failure(Some(503), false), "server_error");
        assert_eq!(
            classify_failure(Some(401), false),
            "blocked_or_unauthorized"
        );
        assert_eq!(classify_failure(Some(404), false), "client_error");
        assert_eq!(classify_failure(Some(302), false), "http_error");
        // A WAF challenge wins over any status.
        assert_eq!(classify_failure(Some(500), true), "waf_challenge");
    }

    #[test]
    fn failure_hint_is_specific_per_class() {
        let url = "https://example.invalid";
        let hint = |status| failure_hint(url, Some(status), false);
        assert!(hint(408).contains("timed out"));
        assert!(hint(503).contains("HTTP 5xx"));
        let rejected = hint(401);
        assert!(rejected.contains("unauthorized") && rejected.contains("HTTP 401"));
        let client = hint(404);
        assert!(client.contains("HTTP 404") && client.contains("payload"));
        assert_eq!(hint(302), format!("request failed for {url}"));
    }

    #[test]
    fn extract_status_reads_tefas_error_through_context() {
        let err = anyhow::Error::new(crate::Error::Http {
            status: 503,
            url: "u".into(),
        })
        .context("while fetching");
        assert_eq!(extract_status(&err), Some(503));
        assert_eq!(extract_status(&anyhow::anyhow!("connection reset")), None);
    }
}
