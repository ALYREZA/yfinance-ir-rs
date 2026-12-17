//! In-memory HTTP response cache (`moka`) and cache modes.

#![allow(clippy::redundant_pub_crate)]

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};

use moka::sync::Cache as MokaCache;
use url::Url;

/// Behavior of the in-memory cache for one API call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheMode {
    /// Use the endpoint's default cache policy.
    ///
    /// Volatile endpoints (quotes, news, order book) bypass the cache by default.
    /// More stable endpoints (history, search, fundamentals) use the cache when
    /// client-side caching is enabled.
    #[default]
    Default,
    /// Read a non-expired entry when present; otherwise fetch and write.
    Use,
    /// Always fetch from the network and write the new response.
    Refresh,
    /// Always fetch from the network; never read or write the cache.
    Bypass,
}

/// Endpoint buckets for per-endpoint TTLs and default modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CacheEndpoint {
    /// TSETMC CDN / legacy market data (quotes, order book, trades, …).
    Tsetmc,
    /// Daily / rolled-up history chart data (any provider).
    History,
    /// Codal filings and statement downloads.
    Codal,
    /// SCI workbook / CPI fetches.
    Sci,
    /// TGJU market API / profile chart.
    Tgju,
    /// Crypto exchange UDF / market stats / order book.
    Crypto,
    /// Symbol search.
    Search,
    /// News (Codal prepared + supervisor messages).
    News,
    /// Catch-all for other HTTP traffic.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EffectiveCacheMode {
    Use,
    Refresh,
    Bypass,
}

impl CacheEndpoint {
    const fn default_mode(self) -> EffectiveCacheMode {
        match self {
            Self::Tsetmc | Self::News | Self::Other => EffectiveCacheMode::Bypass,
            Self::History | Self::Codal | Self::Sci | Self::Tgju | Self::Crypto | Self::Search => {
                EffectiveCacheMode::Use
            }
        }
    }
}

impl CacheMode {
    const fn effective(self, endpoint: CacheEndpoint) -> EffectiveCacheMode {
        match self {
            Self::Default => endpoint.default_mode(),
            Self::Use => EffectiveCacheMode::Use,
            Self::Refresh => EffectiveCacheMode::Refresh,
            Self::Bypass => EffectiveCacheMode::Bypass,
        }
    }

    pub(crate) const fn reads(self, endpoint: CacheEndpoint) -> bool {
        matches!(self.effective(endpoint), EffectiveCacheMode::Use)
    }

    pub(crate) const fn writes(self, endpoint: CacheEndpoint) -> bool {
        matches!(
            self.effective(endpoint),
            EffectiveCacheMode::Use | EffectiveCacheMode::Refresh
        )
    }
}

#[derive(Clone)]
struct CacheEntry {
    body: Arc<str>,
    expires_at: Instant,
}

pub(crate) struct CacheStore {
    entries: MokaCache<String, CacheEntry>,
    default_ttl: Option<Duration>,
    endpoint_ttls: HashMap<CacheEndpoint, Duration>,
}

impl std::fmt::Debug for CacheStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CacheStore")
            .field("default_ttl", &self.default_ttl)
            .field("endpoint_ttls", &self.endpoint_ttls)
            .finish_non_exhaustive()
    }
}

impl CacheStore {
    pub(crate) fn new(
        default_ttl: Option<Duration>,
        endpoint_ttls: HashMap<CacheEndpoint, Duration>,
        max_entries: usize,
    ) -> Self {
        Self {
            entries: MokaCache::builder()
                .max_capacity(max_entries.try_into().unwrap_or(u64::MAX))
                .support_invalidation_closures()
                .build(),
            default_ttl,
            endpoint_ttls,
        }
    }

    fn ttl_for(&self, endpoint: CacheEndpoint, ttl_override: Option<Duration>) -> Option<Duration> {
        ttl_override
            .or_else(|| self.endpoint_ttls.get(&endpoint).copied())
            .or(self.default_ttl)
    }

    pub(crate) fn get_fresh(&self, key: &str) -> Option<Arc<str>> {
        let now = Instant::now();
        let entry = self.entries.get(key)?;
        if now > entry.expires_at {
            self.remove(key);
            return None;
        }
        Some(entry.body)
    }

    pub(crate) fn insert(
        &self,
        endpoint: CacheEndpoint,
        key: String,
        body: &str,
        ttl_override: Option<Duration>,
    ) {
        let Some(ttl) = self.ttl_for(endpoint, ttl_override) else {
            return;
        };
        let now = Instant::now();
        self.prune_expired(now);
        self.entries.insert(
            key,
            CacheEntry {
                body: Arc::from(body),
                expires_at: now + ttl,
            },
        );
        self.entries.run_pending_tasks();
    }

    pub(crate) fn remove(&self, key: &str) {
        self.entries.invalidate(key);
        self.entries.run_pending_tasks();
    }

    pub(crate) fn clear(&self) {
        self.entries.invalidate_all();
        self.entries.run_pending_tasks();
    }

    pub(crate) fn remove_url(&self, url: &Url) {
        let target = url.as_str().to_string();
        let _ = self
            .entries
            .invalidate_entries_if(move |key, _| cache_key_matches_url_str(key, &target));
        self.entries.run_pending_tasks();
    }

    fn prune_expired(&self, now: Instant) {
        let _ = self
            .entries
            .invalidate_entries_if(move |_, entry| now > entry.expires_at);
        self.entries.run_pending_tasks();
    }
}

pub(crate) fn url_cache_key(url: &Url) -> String {
    url.as_str().to_string()
}

pub(crate) fn post_cache_key(url: &Url, body: &str) -> String {
    format!("POST {}\n{body}", url.as_str())
}

fn cache_key_url(key: &str) -> &str {
    if let Some(rest) = key.strip_prefix("POST ")
        && let Some((url, _)) = rest.split_once('\n')
    {
        return url;
    }
    key
}

fn cache_key_matches_url_str(key: &str, url: &str) -> bool {
    cache_key_url(key) == url
}

pub(crate) const DEFAULT_CACHE_MAX_ENTRIES: NonZeroUsize =
    NonZeroUsize::new(1024).expect("non-zero");
