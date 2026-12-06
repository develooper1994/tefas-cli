use crate::config::AppConfig;
use crate::http::NetworkClient;
use anyhow::Context;
use serde_json::Value;
use tokio::runtime::Runtime;

/// Simple blocking runtime wrapper for non-async consumers.
pub struct BlockingClient {
    runtime: Runtime,
    client: NetworkClient,
}

impl BlockingClient {
    /// Create a client with its own tokio runtime; errors if the runtime or HTTP client cannot be built.
    pub fn new(cfg: &AppConfig) -> crate::Result<Self> {
        let runtime = Runtime::new().context("failed to create tokio runtime")?;
        let client = NetworkClient::new(cfg)?;
        Ok(Self { runtime, client })
    }

    /// Blocking version of the network client's preflight call.
    pub fn preflight(&self) -> crate::Result<()> {
        self.runtime.block_on(self.client.preflight())
    }

    /// Fetch `url` and return the response body as text.
    pub fn fetch_text(&self, url: &str) -> crate::Result<String> {
        self.runtime.block_on(self.client.fetch_text(url))
    }

    /// GET `url` and parse the response as JSON.
    pub fn get_json(&self, url: &str) -> crate::Result<Value> {
        self.runtime.block_on(self.client.get_json(url))
    }

    /// POST `payload` as JSON to `url` with the given `Referer` header and parse the JSON response.
    pub fn post_json_with_referer(
        &self,
        url: &str,
        referer: &str,
        payload: &Value,
    ) -> crate::Result<Value> {
        self.runtime
            .block_on(self.client.post_json_with_referer(url, referer, payload))
    }
}
