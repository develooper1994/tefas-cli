use serde::{Deserialize, Serialize};

/// Default per-request timeout in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 25;
/// Default number of retries after a failed request.
pub const DEFAULT_RETRY_COUNT: u32 = 2;
/// Default initial retry backoff in milliseconds.
pub const DEFAULT_RETRY_BACKOFF_MS: u64 = 400;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
/// Which HTTP client implementation sends requests.
pub enum HttpBackend {
    /// `wreq` client with browser TLS fingerprinting.
    Wreq,
    /// Plain `reqwest` client.
    Reqwest,
    /// Native `hyper` client.
    Hyper,
    /// External `curl-impersonate` binary.
    Impcurl,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
/// Which TLS implementation is used for HTTPS.
pub enum TlsBackend {
    /// Pure-Rust TLS (default).
    #[default]
    Rustls,
    /// Platform-native TLS library.
    NativeTls,
    /// Legacy value retained for source and configuration compatibility.
    /// Client construction rejects it: certificate verification is required.
    Insecure,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
/// TLS settings.
pub struct TlsConfig {
    /// TLS implementation to use.
    pub backend: TlsBackend,
    /// TLS handshake timeout in milliseconds; `None` uses the backend default.
    pub timeout_ms: Option<u64>,
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            backend: TlsBackend::Rustls,
            timeout_ms: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
/// Retry policy for failed requests.
pub struct RetryConfig {
    /// Number of retries after the first attempt.
    pub count: u32,
    /// Initial delay between retries in milliseconds.
    pub backoff_ms: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            count: DEFAULT_RETRY_COUNT,
            backoff_ms: DEFAULT_RETRY_BACKOFF_MS,
        }
    }
}
