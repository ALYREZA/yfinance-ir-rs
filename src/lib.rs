//! # yfinance-ir-rs
//!
//! Async-first Rust client for Iranian financial markets.
//!
//! Ports financial behavior from the Python `yfinance-ir` package while matching
//! the public API shape of `yfinance-rs` (`YfClient`, `Ticker`, builders, `paft` models).
//!
//! ## Current status
//!
//! Version `0.2.0` adds `Ticker::news` (Codal prepared filings + TSETMC supervisor
//! messages) on top of the TSETMC daily history slice. Other providers and builders
//! are documented in [`docs/compatibility.md`](../docs/compatibility.md) and
//! implemented incrementally.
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
/// Historical OHLCV builders.
pub mod history;
/// News builders (Codal + TSETMC supervisor messages).
pub mod news;
/// Upstream provider adapters (crate-private implementations).
pub mod providers;
/// Symbol normalization and provider routing.
pub mod resolve;
/// High-level single-symbol façade.
pub mod ticker;

pub use core::{Backoff, RetryConfig, YfClient, YfClientBuilder, YfError};
pub use history::HistoryBuilder;
pub use news::NewsBuilder;
pub use resolve::{
    DataSource, InstrumentKind, ResolvedInstrument, normalize, normalize_with, resolve,
};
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
