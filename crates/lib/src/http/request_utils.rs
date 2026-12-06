use http::Method;
use http::header::HeaderMap;
use url::Url;

pub(crate) fn debug_http_enabled() -> bool {
    std::env::var("NETWORK_DEBUG_HTTP")
        .or_else(|_| std::env::var("TEFAS_DEBUG_HTTP"))
        .map(|v| {
            let s = v.trim();
            s == "1"
                || s.eq_ignore_ascii_case("true")
                || s.eq_ignore_ascii_case("yes")
                || s.eq_ignore_ascii_case("on")
        })
        .unwrap_or(false)
}

pub(crate) fn dump_http_request(method: &Method, url: &str, headers: &HeaderMap) {
    eprintln!("[tefas-network][req] {} {}", method.as_str(), url);
    for (name, value) in headers {
        let value_text = value.to_str().unwrap_or("<non-utf8>");
        eprintln!(
            "[tefas-network][req][header] {}: {}",
            name.as_str(),
            value_text
        );
    }
}

/// Heuristic: does this response body look like the F5/TSPD WAF challenge page
/// rather than real content?
pub fn looks_like_waf_challenge(text: &str) -> bool {
    // Since late 2026 tefas.gov.tr injects the F5 bot-defense (TSPD) script
    // into normal pages too, so its markers only mean "challenge" when the
    // page carries no real Next.js content.
    let has_app_content = text.contains("self.__next_f");
    let bot_defense_marker = text.contains("window[\"failureConfig\"]") || text.contains("/TSPD/");
    (bot_defense_marker && !has_app_content)
        || text.contains("Your support ID is:")
        || text.contains("Request Rejected")
        || text.contains("request rejected")
        || text.contains("Please enable JavaScript to view the page content")
}

pub(crate) fn compute_sec_fetch_site(url: &str, referer: Option<&str>) -> &'static str {
    let Some(rf) = referer else {
        return "none";
    };

    let target = Url::parse(url);
    let source = Url::parse(rf);
    match (target, source) {
        (Ok(target), Ok(source)) => {
            let same_scheme = target.scheme() == source.scheme();
            let same_host = target.host_str() == source.host_str();
            let same_port = target.port_or_known_default() == source.port_or_known_default();
            if same_scheme && same_host && same_port {
                "same-origin"
            } else {
                "cross-site"
            }
        }
        _ => "none",
    }
}
