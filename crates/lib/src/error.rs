//! Error type returned by every public `tefas` API.

/// Result alias used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong when talking to tefas.gov.tr or processing
/// its data.
///
/// The enum is `#[non_exhaustive]`: match the variants you care about and
/// keep a wildcard arm. [`Error::Other`] keeps the full cause chain in
/// [`std::error::Error::source`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server answered with a non-success HTTP status.
    #[error("HTTP {status} from {url}")]
    Http {
        /// HTTP status code.
        status: u16,
        /// Requested URL.
        url: String,
    },
    /// tefas.gov.tr answered with its bot-protection (WAF) challenge page
    /// instead of data, even after the configured retries.
    #[error("blocked by the tefas.gov.tr bot protection: {hint}")]
    Blocked {
        /// Requested URL.
        url: String,
        /// What to try next (different backend, slower rate, ...).
        hint: String,
    },
    /// Connecting, sending or receiving failed (DNS, TLS, timeout, ...).
    #[error("network error: {0}")]
    Network(String),
    /// A response or document could not be parsed.
    #[error("parse error: {0}")]
    Parse(String),
    /// An argument passed by the caller is invalid.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// A requested fund, operation or record does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// Local file system error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// JSON (de)serialization error.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// Local SQLite archive error (feature `archive`).
    #[error("archive error: {0}")]
    Archive(String),
    /// Any other error.
    #[error(transparent)]
    Other(Box<dyn std::error::Error + Send + Sync + 'static>),
}

impl Error {
    /// HTTP status code, if this is an [`Error::Http`].
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// `true` for errors that may succeed when retried later (network
    /// failures, bot protection, 408, 429 and 5xx responses). Agrees with the
    /// client's own retry policy.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) | Self::Blocked { .. } => true,
            Self::Http { status, .. } => *status == 408 || *status == 429 || *status >= 500,
            _ => false,
        }
    }
}

impl From<anyhow::Error> for Error {
    fn from(err: anyhow::Error) -> Self {
        let err = match err.downcast::<Error>() {
            Ok(e) => return e,
            Err(e) => e,
        };
        let err = match err.downcast::<std::io::Error>() {
            Ok(e) => return Self::Io(e),
            Err(e) => e,
        };
        let err = match err.downcast::<serde_json::Error>() {
            Ok(e) => return Self::Json(e),
            Err(e) => e,
        };
        #[cfg(feature = "archive")]
        if err.downcast_ref::<rusqlite::Error>().is_some() {
            return Self::Archive(format!("{err:#}"));
        }
        if is_network_error(&err) {
            return Self::Network(format!("{err:#}"));
        }
        Self::Other(err.into())
    }
}

fn is_network_error(err: &anyhow::Error) -> bool {
    if err.downcast_ref::<reqwest::Error>().is_some() {
        return true;
    }
    #[cfg(feature = "wreq-backend")]
    if err.downcast_ref::<wreq::Error>().is_some() {
        return true;
    }
    #[cfg(feature = "hyper-backend")]
    if err.downcast_ref::<hyper::Error>().is_some()
        || err
            .downcast_ref::<hyper_util::client::legacy::Error>()
            .is_some()
    {
        return true;
    }
    err.downcast_ref::<tokio::time::error::Elapsed>().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anyhow_round_trip_keeps_typed_errors() {
        let e = anyhow::Error::new(Error::Http {
            status: 503,
            url: "u".into(),
        })
        .context("while fetching");
        let e = Error::from(e);
        assert_eq!(e.status(), Some(503));
        assert!(e.is_transient());
    }

    #[test]
    fn anyhow_io_and_other() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "x");
        assert!(matches!(Error::from(anyhow::Error::new(io)), Error::Io(_)));
        let other = Error::from(anyhow::anyhow!("boom").context("outer"));
        assert!(matches!(other, Error::Other(_)));
        assert_eq!(other.to_string(), "outer");
        assert!(!other.is_transient());
    }

    #[test]
    fn transient_matches_the_retry_policy() {
        let http = |status| Error::Http {
            status,
            url: "u".into(),
        };
        for status in [408, 429, 500, 503] {
            assert!(http(status).is_transient(), "{status}");
        }
        for status in [400, 403, 404] {
            assert!(!http(status).is_transient(), "{status}");
        }
    }
}
