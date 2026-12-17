//! # yfinance-ir-rs
//!
//! Async-first Rust client for Iranian financial markets.
//!
//! Ports financial behavior from the Python `yfinance-ir` package while matching
//! the public API shape of `yfinance-rs` (`YfClient`, `Ticker`, builders, `paft` models).
//!
//! Optional Cargo features: `dataframe` (`paft` `DataFrame` traits) and `tracing`
//! (instrumented public entry points and HTTP retries).
//!
//! ## Coverage
//!
//! - **TSETMC**: daily, rolled-up (`5d` through `10y`) and intraday (1s–12h, rebuilt from trades) history with client-side
//!   corporate-action adjustment, index history, quotes / info / fast info, order book,
//!   client types, major holders, options, symbol search, news.
//! - **Codal**: income statement, balance sheet, cash flow (annual and interim) and
//!   monthly activity reports, as wide [`StatementTable`]s.
//! - **SCI**: monthly CPI (`CPI`, `CPI_URBAN`, `CPI_RURAL`) history and info.
//! - **TGJU**: FX / gold / coin daily series (`USD`, `GOLD18`, `COIN`, …).
//! - **Crypto**: Nobitex / Wallex pairs (`BTC-IRT`, `ETH-USDT`, …) via public UDF REST
//!   ([`CryptoExchange`] on the client builder).
//! - **World venues**: `VENUE:SYMBOL` history and quotes for crypto exchanges,
//!   crypto-cap charts, Yahoo, Alpaca, MOEX, Oanda, biquote, prediction markets,
//!   and `CoinMarketCap` gauges. Prices stay in the venue currency. Only
//!   [`YfClientBuilder::alpaca_credentials`], [`YfClientBuilder::oanda_token`],
//!   and [`YfClientBuilder::coinmarketcap_key`] need a key.
//!
//! Monetary values are Rial (`IRR`) by default; set
//! [`YfClientBuilder::display_currency`] (or `.currency(...)` on builders) to Toman
//! (`IRT`, Rial ÷ 10). Index and CPI levels are points and are never scaled.
//!
//! ## Quick start
//!
//! ```no_run
//! use yfinance_ir_rs::{Interval, Range, Ticker, YfClient};
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let client = YfClient::default();
//!     let ticker = Ticker::new(&client, "فولاد");
//!     let history = ticker
//!         .history(Some(Range::M6), Some(Interval::D1), false)
//!         .await?;
//!     if let Some(last) = history.last() {
//!         println!("last close={}", last.ohlc.close);
//!     }
//!     Ok(())
//! }
//! ```
//!
//! ## Upstream references
//!
//! - Python: `yfinance-ir` @ `6e9f039acb9fd017259f2d52357e0336fb6fa1d7`
//! - Rust API: `yfinance-rs` @ `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1`
#![warn(missing_docs)]

/// Core client, transport, and error types.
pub mod core;
/// Multi-symbol history downloads.
pub mod download;
/// Codal financial statements.
pub mod fundamentals;
/// CoinMarketCap Fear & Greed and Altcoin Season gauges.
pub mod gauges;
/// Historical OHLCV builders.
pub mod history;
/// Order book, client types, holders and options.
pub mod market;
/// News builders (Codal + TSETMC supervisor messages).
pub mod news;
/// Upstream provider adapters (crate-private implementations).
pub mod providers;
/// Quotes, fast info and instrument info.
pub mod quote;
/// Symbol normalization and provider routing.
pub mod resolve;
/// Symbol search.
pub mod search;
/// High-level single-symbol façade.
pub mod ticker;

pub use core::{
    Backoff, CacheEndpoint, CacheMode, CalendarPref, CallOptions, CryptoExchange, DataQuality,
    DisplayCurrency, ProjectionIssue, RetryConfig, YfClient, YfClientBuilder, YfDiagnostics,
    YfError, YfResponse, YfWarning,
};
pub use download::{
    DownloadBuilder, DownloadConcurrency, DownloadEntry, DownloadFailure, DownloadResponse,
};
pub use fundamentals::StatementTable;
pub use gauges::{MarketGauge, altcoin_season, fear_greed};
pub use history::HistoryBuilder;
pub use market::{
    ClientTypeDay, ClientTypes, MajorHolder, OptionChain, OptionContract, OptionUnderlying,
    OrderBook, OrderBookLevel,
};
pub use news::NewsBuilder;
pub use quote::{FastInfo, Info, MarketState, Quote, QuotesBuilder, quotes};
pub use resolve::{
    DataSource, InstrumentKind, ResolvedInstrument, normalize, normalize_with, resolve,
};
pub use search::{SearchBuilder, SearchResponse, SearchResult, search};
pub use ticker::Ticker;

pub use paft::market::Action;
pub use paft::market::news::NewsArticle;
pub use paft::market::requests::history::{Interval, Range};
pub use paft::market::responses::history::{
    AdjustmentAnchor, AdjustmentMethod, Candle, CorporateActionAdjustmentCause,
    CorporateActionAdjustmentCauses, HistoryMeta, HistoryResponse, Ohlc, OhlcPriceBasis,
    PriceBasis,
};
pub use paft::money::{Currency, Money, Price, PriceAmount, QuantityAmount};
pub use paft::{Decimal, NonNegativeDecimal, Ratio};

/// Optional Polars / `paft` `DataFrame` conversion helpers (feature `dataframe`).
#[cfg(feature = "dataframe")]
pub mod dataframe {
    pub use paft::dataframe::*;
}

#[cfg(feature = "dataframe")]
pub use dataframe::{Columnar, Decimal128Encode, ToDataFrame, ToDataFrameVec};
