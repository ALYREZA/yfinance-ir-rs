//! Shared HTTP client and builder.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use url::Url;

use crate::core::YfError;
use crate::core::retry::RetryConfig;

const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
    "(KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"
);

const DEFAULT_TSETMC_BASE: &str = "https://cdn.tsetmc.com/api";
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
struct ClientInner {
    http: Client,
    retry: RetryConfig,
    tsetmc_base: Url,
    min_interval: Duration,
}

/// Async HTTP client shared by all market data builders.
#[derive(Clone)]
pub struct YfClient {
    inner: Arc<ClientInner>,
}

impl std::fmt::Debug for YfClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YfClient")
            .field("tsetmc_base", &self.inner.tsetmc_base)
            .field("retry_enabled", &self.inner.retry.enabled)
            .finish_non_exhaustive()
    }
}

impl Default for YfClient {
    fn default() -> Self {
        Self::builder()
            .build()
            .expect("default YfClient builder settings are valid")
    }
}

impl YfClient {
    /// Start a fluent client builder.
    #[must_use]
    pub fn builder() -> YfClientBuilder {
        YfClientBuilder::default()
    }

    /// Current retry configuration.
    #[must_use]
    pub fn retry_config(&self) -> &RetryConfig {
        &self.inner.retry
    }

    pub(crate) fn http(&self) -> &Client {
        &self.inner.http
    }

    pub(crate) fn tsetmc_base(&self) -> &Url {
        &self.inner.tsetmc_base
    }

    pub(crate) fn min_interval(&self) -> Duration {
        self.inner.min_interval
    }

    pub(crate) fn retry(&self) -> &RetryConfig {
        &self.inner.retry
    }
}

/// Builder for [`YfClient`].
#[derive(Debug, Clone)]
pub struct YfClientBuilder {
    user_agent: String,
    retry: RetryConfig,
    timeout: Duration,
    connect_timeout: Duration,
    tsetmc_base: Option<Url>,
    min_interval: Duration,
    custom_client: Option<Client>,
}

impl Default for YfClientBuilder {
    fn default() -> Self {
        Self {
            user_agent: USER_AGENT.to_owned(),
            retry: RetryConfig::default(),
            timeout: DEFAULT_REQUEST_TIMEOUT,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            tsetmc_base: None,
            min_interval: Duration::from_millis(100),
            custom_client: None,
        }
    }
}

impl YfClientBuilder {
    /// Override the browser-like User-Agent.
    #[must_use]
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }

    /// Set retry policy.
    #[must_use]
    pub fn retry_config(mut self, cfg: RetryConfig) -> Self {
        self.retry = cfg;
        self
    }

    /// Enable or disable retries.
    #[must_use]
    pub const fn retry_enabled(mut self, yes: bool) -> Self {
        self.retry.enabled = yes;
        self
    }

    /// Per-request timeout.
    #[must_use]
    pub const fn timeout(mut self, dur: Duration) -> Self {
        self.timeout = dur;
        self
    }

    /// Connect timeout.
    #[must_use]
    pub const fn connect_timeout(mut self, dur: Duration) -> Self {
        self.connect_timeout = dur;
        self
    }

    /// Override TSETMC CDN API base (useful for offline mocks).
    #[must_use]
    pub fn tsetmc_base(mut self, url: Url) -> Self {
        self.tsetmc_base = Some(url);
        self
    }

    /// Minimum delay between requests to the same host.
    #[must_use]
    pub const fn min_interval(mut self, dur: Duration) -> Self {
        self.min_interval = dur;
        self
    }

    /// Inject a preconfigured `reqwest::Client`.
    #[must_use]
    pub fn custom_client(mut self, client: Client) -> Self {
        self.custom_client = Some(client);
        self
    }

    /// Build the client.
    ///
    /// # Errors
    /// Returns [`YfError`] when default base URLs cannot be parsed or the HTTP
    /// client cannot be constructed.
    pub fn build(self) -> Result<YfClient, YfError> {
        let http = match self.custom_client {
            Some(client) => client,
            None => Client::builder()
                .user_agent(self.user_agent)
                .timeout(self.timeout)
                .connect_timeout(self.connect_timeout)
                .gzip(true)
                .brotli(true)
                .deflate(true)
                .build()
                .map_err(|err| YfError::Http(err.to_string()))?,
        };

        let tsetmc_base = match self.tsetmc_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_TSETMC_BASE)?,
        };

        Ok(YfClient {
            inner: Arc::new(ClientInner {
                http,
                retry: self.retry,
                tsetmc_base,
                min_interval: self.min_interval,
            }),
        })
    }
}
