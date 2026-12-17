//! Shared HTTP client and builder.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use url::Url;

use crate::core::YfError;
use crate::core::cache::{
    CacheEndpoint, CacheStore, DEFAULT_CACHE_MAX_ENTRIES, post_cache_key, url_cache_key,
};
use crate::core::prefs::{CalendarPref, CryptoExchange, DisplayCurrency};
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
const DEFAULT_TGJU_BASE: &str = "https://api.tgju.org/v1/market";
const DEFAULT_TGJU_PROFILE: &str = "https://www.tgju.org/profile/";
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
    tgju_base: Url,
    tgju_profile: Url,
    crypto_base: Url,
    crypto_exchange: CryptoExchange,
    min_interval: Duration,
    display_currency: DisplayCurrency,
    calendar: CalendarPref,
    cache: Option<Arc<CacheStore>>,
    /// When set, world-venue requests are sent to this origin (offline tests).
    world_upstream: Option<Url>,
    alpaca_key_id: Option<String>,
    alpaca_secret: Option<String>,
    oanda_token: Option<String>,
    oanda_practice: bool,
    coinmarketcap_key: Option<String>,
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
            .field("cache_enabled", &self.inner.cache.is_some())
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

    pub(crate) fn tgju_base(&self) -> &Url {
        &self.inner.tgju_base
    }

    pub(crate) fn tgju_profile(&self) -> &Url {
        &self.inner.tgju_profile
    }

    pub(crate) fn crypto_base(&self) -> &Url {
        &self.inner.crypto_base
    }

    /// Configured crypto exchange (Nobitex by default).
    #[must_use]
    pub fn crypto_exchange(&self) -> CryptoExchange {
        self.inner.crypto_exchange
    }

    pub(crate) fn min_interval(&self) -> Duration {
        self.inner.min_interval
    }

    pub(crate) fn retry(&self) -> &RetryConfig {
        &self.inner.retry
    }

    /// Returns `true` if in-memory response caching is enabled for this client.
    #[must_use]
    pub fn cache_enabled(&self) -> bool {
        self.inner.cache.is_some()
    }

    /// Clears the in-memory response cache when caching is enabled.
    pub fn clear_cache(&self) {
        if let Some(store) = &self.inner.cache {
            store.clear();
        }
    }

    /// Invalidates any cached entries for `url` (GET and POST keys).
    pub fn invalidate_cache_entry(&self, url: &Url) {
        if let Some(store) = &self.inner.cache {
            store.remove_url(url);
        }
    }

    pub(crate) fn cache_get_key(&self, key: &str) -> Option<Arc<str>> {
        self.inner.cache.as_ref()?.get_fresh(key)
    }

    pub(crate) fn cache_put_key(
        &self,
        endpoint: CacheEndpoint,
        key: String,
        body: &str,
        ttl_override: Option<Duration>,
    ) {
        if let Some(store) = &self.inner.cache {
            store.insert(endpoint, key, body, ttl_override);
        }
    }

    pub(crate) fn url_cache_key(url: &Url) -> String {
        url_cache_key(url)
    }

    pub(crate) fn post_cache_key(url: &Url, body: &str) -> String {
        post_cache_key(url, body)
    }

    /// Rewrite a world-venue URL onto [`YfClientBuilder::world_upstream`] when one is set.
    pub(crate) fn map_world_url(&self, raw: &str) -> Result<Url, YfError> {
        let mut url = Url::parse(raw)?;
        if let Some(base) = &self.inner.world_upstream {
            url.set_scheme(base.scheme()).map_err(|()| {
                YfError::Url(format!("cannot use scheme {} for {raw}", base.scheme()))
            })?;
            url.set_host(base.host_str())
                .map_err(|_| YfError::Url(format!("cannot use host of {base} for {raw}")))?;
            let _ = url.set_port(base.port());
        }
        Ok(url)
    }

    pub(crate) fn alpaca_key_id(&self) -> Option<&str> {
        self.inner.alpaca_key_id.as_deref()
    }

    pub(crate) fn alpaca_secret(&self) -> Option<&str> {
        self.inner.alpaca_secret.as_deref()
    }

    pub(crate) fn oanda_token(&self) -> Option<&str> {
        self.inner.oanda_token.as_deref()
    }

    pub(crate) fn oanda_practice(&self) -> bool {
        self.inner.oanda_practice
    }

    pub(crate) fn coinmarketcap_key(&self) -> Option<&str> {
        self.inner.coinmarketcap_key.as_deref()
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
    tgju_base: Option<Url>,
    tgju_profile: Option<Url>,
    crypto_base: Option<Url>,
    crypto_exchange: CryptoExchange,
    min_interval: Duration,
    display_currency: DisplayCurrency,
    calendar: CalendarPref,
    custom_client: Option<Client>,
    cache_ttl: Option<Duration>,
    cache_ttls: HashMap<CacheEndpoint, Duration>,
    cache_max_entries: NonZeroUsize,
    world_upstream: Option<Url>,
    alpaca_key_id: Option<String>,
    alpaca_secret: Option<String>,
    oanda_token: Option<String>,
    oanda_practice: bool,
    coinmarketcap_key: Option<String>,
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
            tgju_base: None,
            tgju_profile: None,
            crypto_base: None,
            crypto_exchange: CryptoExchange::Nobitex,
            min_interval: Duration::from_millis(100),
            display_currency: DisplayCurrency::Irr,
            calendar: CalendarPref::Gregorian,
            custom_client: None,
            cache_ttl: None,
            cache_ttls: HashMap::new(),
            cache_max_entries: DEFAULT_CACHE_MAX_ENTRIES,
            world_upstream: None,
            alpaca_key_id: None,
            alpaca_secret: None,
            oanda_token: None,
            oanda_practice: true,
            coinmarketcap_key: None,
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

    /// Override TGJU market API base (`api.tgju.org/v1/market`).
    #[must_use]
    pub fn tgju_base(mut self, url: Url) -> Self {
        self.tgju_base = Some(url);
        self
    }

    /// Override TGJU profile base (`www.tgju.org/profile`).
    #[must_use]
    pub fn tgju_profile(mut self, url: Url) -> Self {
        self.tgju_profile = Some(url);
        self
    }

    /// Override crypto exchange public REST base (Nobitex / Wallex).
    #[must_use]
    pub fn crypto_base(mut self, url: Url) -> Self {
        self.crypto_base = Some(url);
        self
    }

    /// Select the crypto exchange used for `BTC-IRT`-style pairs.
    #[must_use]
    pub const fn crypto_exchange(mut self, exchange: CryptoExchange) -> Self {
        self.crypto_exchange = exchange;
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

    /// Enable in-memory response caching with a default TTL for all endpoints.
    ///
    /// Caching stays disabled until this or [`Self::cache_ttl_for`] is set.
    #[must_use]
    pub const fn cache_ttl(mut self, dur: Duration) -> Self {
        self.cache_ttl = Some(dur);
        self
    }

    /// Override the TTL for one [`CacheEndpoint`]. Enables caching even when no
    /// default TTL is set.
    #[must_use]
    pub fn cache_ttl_for(mut self, endpoint: CacheEndpoint, dur: Duration) -> Self {
        self.cache_ttls.insert(endpoint, dur);
        self
    }

    /// Maximum number of cached HTTP bodies (default 1024).
    #[must_use]
    pub const fn cache_max_entries(mut self, max_entries: NonZeroUsize) -> Self {
        self.cache_max_entries = max_entries;
        self
    }

    /// Inject a preconfigured `reqwest::Client`.
    #[must_use]
    pub fn custom_client(mut self, client: Client) -> Self {
        self.custom_client = Some(client);
        self
    }

    /// Send Binance, Yahoo, and the other world-venue requests to this origin.
    ///
    /// The path and query are kept. Used by offline tests and private mirrors.
    #[must_use]
    pub fn world_upstream(mut self, url: Url) -> Self {
        self.world_upstream = Some(url);
        self
    }

    /// Alpaca market-data key id and secret (`APCA-API-KEY-ID` / `APCA-API-SECRET-KEY`).
    #[must_use]
    pub fn alpaca_credentials(
        mut self,
        key_id: impl Into<String>,
        secret: impl Into<String>,
    ) -> Self {
        self.alpaca_key_id = Some(key_id.into());
        self.alpaca_secret = Some(secret.into());
        self
    }

    /// Oanda personal access token. Practice (`api-fxpractice`) is the default host.
    #[must_use]
    pub fn oanda_token(mut self, token: impl Into<String>) -> Self {
        self.oanda_token = Some(token.into());
        self
    }

    /// Use Oanda's live host (`api-fxtrade`) instead of the practice host.
    #[must_use]
    pub const fn oanda_practice(mut self, practice: bool) -> Self {
        self.oanda_practice = practice;
        self
    }

    /// `CoinMarketCap` Pro key for Fear & Greed and Altcoin Season (`X-CMC_PRO_API_KEY`).
    #[must_use]
    pub fn coinmarketcap_key(mut self, key: impl Into<String>) -> Self {
        self.coinmarketcap_key = Some(key.into());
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
        let tgju_base = match self.tgju_base {
            Some(url) => url,
            None => Url::parse(DEFAULT_TGJU_BASE)?,
        };
        let tgju_profile = match self.tgju_profile {
            Some(url) => url,
            None => Url::parse(DEFAULT_TGJU_PROFILE)?,
        };
        let crypto_base = match self.crypto_base {
            Some(url) => url,
            None => Url::parse(self.crypto_exchange.default_base())?,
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
                tgju_base,
                tgju_profile,
                crypto_base,
                crypto_exchange: self.crypto_exchange,
                min_interval: self.min_interval,
                display_currency: self.display_currency,
                calendar: self.calendar,
                cache: (self.cache_ttl.is_some() || !self.cache_ttls.is_empty()).then(|| {
                    Arc::new(CacheStore::new(
                        self.cache_ttl,
                        self.cache_ttls,
                        self.cache_max_entries.get(),
                    ))
                }),
                world_upstream: self.world_upstream,
                alpaca_key_id: self.alpaca_key_id,
                alpaca_secret: self.alpaca_secret,
                oanda_token: self.oanda_token,
                oanda_practice: self.oanda_practice,
                coinmarketcap_key: self.coinmarketcap_key,
            }),
        })
    }
}
