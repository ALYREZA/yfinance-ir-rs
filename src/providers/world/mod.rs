//! International venues addressed as `VENUE:SYMBOL`.
//!
//! Candles, quotes, search, and (Binance / Bybit) order books. Prices stay in the
//! venue's own currency. Alpaca, Oanda, and `CoinMarketCap` gauges need keys on
//! [`crate::YfClientBuilder`]. MOEX's free feed is delayed 15 minutes by the exchange.
//! biquote history is short and indicative.

mod bars;
mod book;
mod candles;
mod http;
mod quotes;
mod search;
mod symbol;

use chrono::{DateTime, Utc};
use paft::market::requests::history::Interval;
use paft::market::responses::history::HistoryResponse;
use rust_decimal::Decimal;

use crate::core::{YfClient, YfError, decimal_from_f64};
use crate::history::Window;
use crate::market::OrderBook;
use crate::quote::Quote;
use crate::resolve::{DataSource, ResolvedInstrument};
use crate::search::SearchResponse;

pub use symbol::parse;

/// One `CoinMarketCap` gauge reading.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MarketGauge {
    /// `Fear & Greed` or `Altcoin Season`.
    pub name: &'static str,
    /// Index value published by `CoinMarketCap`.
    pub value: Decimal,
    /// The provider's classification, when the payload includes one.
    pub classification: Option<String>,
    /// When `CoinMarketCap` stamped the reading.
    pub updated: Option<DateTime<Utc>>,
}

pub fn resolve_offline(raw: &str) -> Result<Option<ResolvedInstrument>, YfError> {
    Ok(parse(raw)?.as_ref().map(symbol::instrument))
}

pub async fn fetch_history(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    interval: Interval,
    window: Window,
    now: DateTime<Utc>,
) -> Result<HistoryResponse, YfError> {
    candles::fetch(client, instrument, interval, window, now).await
}

pub async fn fetch_quote(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Quote, YfError> {
    quotes::fetch(client, instrument).await
}

pub async fn fetch_orderbook(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<OrderBook, YfError> {
    book::fetch(client, instrument).await
}

pub const fn has_orderbook(source: DataSource) -> bool {
    book::serves(source)
}

pub async fn search(
    client: &YfClient,
    source: DataSource,
    query: &str,
    limit: usize,
) -> Result<SearchResponse, YfError> {
    search::fetch(client, source, query, limit).await
}

/// Latest Crypto Fear & Greed reading. Needs [`crate::YfClientBuilder::coinmarketcap_key`].
///
/// # Errors
/// Returns [`YfError::InvalidParams`] when the key is missing, or a transport / payload error.
pub async fn fear_greed(client: &YfClient) -> Result<MarketGauge, YfError> {
    gauge(
        client,
        "https://pro-api.coinmarketcap.com/v3/fear-and-greed/latest",
        "Fear & Greed",
        "value",
        "value_classification",
        "update_time",
    )
    .await
}

/// Latest Altcoin Season index. Needs [`crate::YfClientBuilder::coinmarketcap_key`].
///
/// # Errors
/// Returns [`YfError::InvalidParams`] when the key is missing, or a transport / payload error.
pub async fn altcoin_season(client: &YfClient) -> Result<MarketGauge, YfError> {
    gauge(
        client,
        "https://pro-api.coinmarketcap.com/v1/altcoin-season-index/latest",
        "Altcoin Season",
        "altcoin_index",
        "altcoin_index_classification",
        "snapshot_time",
    )
    .await
}

async fn gauge(
    client: &YfClient,
    url: &str,
    name: &'static str,
    value_field: &str,
    class_field: &str,
    time_field: &str,
) -> Result<MarketGauge, YfError> {
    let key = client
        .coinmarketcap_key()
        .ok_or_else(|| http::missing_key("CoinMarketCap API key"))?;
    let mut headers = reqwest::header::HeaderMap::new();
    let (header_name, header_value) = http::header("x-cmc_pro_api_key", key)?;
    headers.insert(header_name, header_value);
    let payload = http::get_value(client, url, headers).await?;
    let data = payload
        .get("data")
        .ok_or_else(|| YfError::InvalidData(format!("{name} payload had no data")))?;
    let value = data
        .get(value_field)
        .and_then(bars::num)
        .and_then(decimal_from_f64)
        .ok_or_else(|| YfError::MissingData(format!("{name} had no {value_field}")))?;
    let classification = data
        .get(class_field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let updated = data
        .get(time_field)
        .and_then(serde_json::Value::as_str)
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
        .map(|dt| dt.with_timezone(&Utc));
    Ok(MarketGauge {
        name,
        value,
        classification,
        updated,
    })
}
