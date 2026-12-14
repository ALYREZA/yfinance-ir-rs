//! High-level single-symbol façade.

use paft::market::news::NewsArticle;
use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::Candle;

use crate::core::{YfClient, YfError};
use crate::history::HistoryBuilder;
use crate::news::NewsBuilder;

/// High-level interface for one Iranian market symbol.
#[derive(Debug, Clone)]
pub struct Ticker {
    client: YfClient,
    symbol: String,
}

impl Ticker {
    /// Bind a symbol to a shared [`YfClient`].
    #[must_use]
    pub fn new(client: &YfClient, symbol: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            symbol: symbol.into(),
        }
    }

    /// Symbol string supplied at construction.
    #[must_use]
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// Start a fluent history builder for this ticker.
    #[must_use]
    pub fn history_builder(&self) -> HistoryBuilder {
        HistoryBuilder::new(&self.client, self.symbol.clone())
    }

    /// Fetch daily (or requested) history candles.
    ///
    /// The `prepost` flag is accepted for API compatibility with `yfinance-rs`
    /// and is ignored for Iranian cash markets (no extended-hours session).
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures from [`HistoryBuilder`].
    pub async fn history(
        &self,
        range: Option<Range>,
        interval: Option<Interval>,
        prepost: bool,
    ) -> Result<Vec<Candle>, YfError> {
        let _ = prepost;
        let mut builder = self.history_builder();
        if let Some(range) = range {
            builder = builder.range(range);
        }
        if let Some(interval) = interval {
            builder = builder.interval(interval);
        }
        builder.fetch().await
    }

    /// Returns a [`NewsBuilder`] for Codal filings and TSETMC supervisor messages.
    #[must_use]
    pub fn news_builder(&self) -> NewsBuilder {
        NewsBuilder::new(&self.client, self.symbol.clone())
    }

    /// Fetches the latest news articles for the ticker.
    ///
    /// Combines Codal prepared filings and TSETMC supervisor messages (same
    /// behavior as `yfinance-ir` `Ticker.news`).
    ///
    /// # Errors
    ///
    /// Returns [`YfError::Unsupported`] for non-TSETMC instruments, or resolve /
    /// transport / mapping failures from [`NewsBuilder`].
    pub async fn news(&self) -> Result<Vec<NewsArticle>, YfError> {
        self.news_builder().fetch().await
    }
}
