//! High-level single-symbol façade.

use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::Candle;

use crate::core::{YfClient, YfError};
use crate::history::HistoryBuilder;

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
}
