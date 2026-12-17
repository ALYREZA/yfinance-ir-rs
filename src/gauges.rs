//! CoinMarketCap market gauges.
//!
//! Fear & Greed and Altcoin Season need a Pro key
//! ([`crate::YfClientBuilder::coinmarketcap_key`]). Chart the same series as
//! `CMC:FEAR_GREED` and `CMC:ALTCOIN_SEASON`.

pub use crate::providers::world::{MarketGauge, altcoin_season, fear_greed};
