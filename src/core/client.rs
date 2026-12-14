//! Shared HTTP client and builder.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use url::Url;

use crate::core::YfError;
use crate::core::prefs::{CalendarPref, DisplayCurrency};
use crate::core::retry::RetryConfig;

const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
    "(KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"
);

const DEFAULT_TSETMC_BASE: &str = "https://cdn.tsetmc.com/api";
const DEFAULT_TSETMC_OLD_BASE: &str = "https://old.tsetmc.com";
const DEFAULT_CODAL_SEARCH: &str = "https://search.codal.ir/api/search/v2/q";
const DEFAULT_CODAL_BASE: &str = "https://www.codal.ir";
const DEFAULT_SCI_BASE: &str = "https://amar.org.ir";
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
struct ClientInner {
    http: Client,
    /// Dedicated client that accepts invalid certs (SCI amar.org.ir intermediate).
    sci_http: Client,
    retry: RetryConfig,
    tsetmc_base: Url,
    tsetmc_old_base: Url,
    codal_search: Url,
    codal_base: Url,
    sci_base: Url,
    min_interval: Duration,
    display_currency: DisplayCurrency,
    calendar: CalendarPref,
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
            .field("display_currency", &self.inner.display_currency)
            .field("calendar", &self.inner.calendar)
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

    /// Client-wide display currency preference.
    #[must_use]
    pub fn display_currency(&self) -> DisplayCurrency {
        self.inner.display_currency
    }

    /// Client-wide calendar preference.
    #[must_use]
    pub fn calendar(&self) -> CalendarPref {
        self.inner.calendar
    }

    pub(crate) fn http(&self) -> &Client {
        &self.inner.http
    }

    pub(crate) fn sci_http(&self) -> &Client {
        &self.inner.sci_http
    }

    pub(crate) fn tsetmc_base(&self) -> &Url {
        &self.inner.tsetmc_base
    }

    pub(crate) fn tsetmc_old_base(&self) -> &Url {
        &self.inner.tsetmc_old_base
    }

    pub(crate) fn codal_search(&self) -> &Url {
        &self.inner.codal_search
    }

    pub(crate) fn codal_base(&self) -> &Url {
        &self.inner.codal_base
    }

    pub(crate) fn sci_base(&self) -> &Url {
        &self.inner.sci_base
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
    tsetmc_old_base: Option<Url>,
    codal_search: Option<Url>,
    codal_base: Option<Url>,
    sci_base: Option<Url>,
    min_interval: Duration,
    display_currency: DisplayCurrency,
    calendar: CalendarPref,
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
            tsetmc_old_base: None,
            codal_search: None,
            codal_base: None,
            sci_base: None,
            min_interval: Duration::from_millis(100),
            display_currency: DisplayCurrency::Irr,
            calendar: CalendarPref::Gregorian,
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

    /// Override TSETMC legacy (`old.tsetmc.com`) base.
    #[must_use]
    pub fn tsetmc_old_base(mut self, url: Url) -> Self {
        self.tsetmc_old_base = Some(url);
        self
    }

    /// Override Codal search API URL.
    #[must_use]
    pub fn codal_search(mut self, url: Url) -> Self {
        self.codal_search = Some(url);
        self
    }

    /// Override Codal site base (letter HTML).
    #[must_use]
    pub fn codal_base(mut self, url: Url) -> Self {
        self.codal_base = Some(url);
        self
    }

    /// Override SCI (`amar.org.ir`) base.
    #[must_use]
    pub fn sci_base(mut self, url: Url) -> Self {
        self.sci_base = Some(url);
        self
    }

    /// Default display currency for monetary fields and candles.
    #[must_use]
    pub const fn display_currency(mut self, currency: DisplayCurrency) -> Self {
        self.display_currency = currency;
        self
    }

    /// Default calendar for period/`ytd` and Jalali helpers.
    #[must_use]
    pub const fn calendar(mut self, calendar: CalendarPref) -> Self {
        self.calendar = calendar;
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
                .user_agent(self.user_agent.clone())
                .timeout(self.timeout)
                .connect_timeout(self.connect_timeout)
                .gzip(true)
                .brotli(true)
                .deflate(true)
                .build()
                .map_err(|err| YfError::Http(err.to_string()))?,
        };

        let sci_http = Client::builder()
            .user_agent(self.user_agent)
            .timeout(Duration::from_secs(120))
            .connect_timeout(self.connect_timeout)
            .danger_accept_invalid_certs(true)
            .gzip(true)
            .brotli(true)
            .deflate(true)
            .build()
            .map_err(|err| YfError::Http(err.to_string()))?;

        let tsetmc_base = match self.tsetmc_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_TSETMC_BASE)?,
        };
        let tsetmc_old_base = match self.tsetmc_old_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_TSETMC_OLD_BASE)?,
        };
        let codal_search = match self.codal_search {
            Some(url) => url,
            None => Url::parse(DEFAULT_CODAL_SEARCH)?,
        };
        let codal_base = match self.codal_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_CODAL_BASE)?,
        };
        let sci_base = match self.sci_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_SCI_BASE)?,
        };

        Ok(YfClient {
            inner: Arc::new(ClientInner {
                http,
                sci_http,
                retry: self.retry,
                tsetmc_base,
                tsetmc_old_base,
                codal_search,
                codal_base,
                sci_base,
                min_interval: self.min_interval,
                display_currency: self.display_currency,
                calendar: self.calendar,
            }),
        })
    }
}
