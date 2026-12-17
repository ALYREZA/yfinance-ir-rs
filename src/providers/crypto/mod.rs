//! Nobitex / Wallex crypto via public REST (no `ccxt` dependency).
//!
//! Ports the feeds `yfinance_ir.sources.crypto` uses after ccxt-ir's broken
//! `fetch_ohlcv` / `fetch_order_book`:
//!
//! - History: `TradingView` UDF (`/market/udf/history` on Nobitex, `/v1/udf/history`
//!   on Wallex). Bars are **Toman** for Rial quotes; page backwards until `from`.
//! - Ticker: Nobitex `/market/stats` (Rial for `*-rls`), Wallex `/v1/markets`.
//! - Order book: Nobitex `/v3/orderbook/{PAIR}` (Rial for Rial quotes).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::Value;

use crate::core::prefs::CryptoExchange;
use crate::core::{YfClient, YfError, get_json};

const RIAL_QUOTES: &[&str] = &["IRT", "IRR", "RLS"];

const fn default_since() -> NaiveDate {
    // 2018-01-01 — same default as the Python crypto module.
    match NaiveDate::from_ymd_opt(2018, 1, 1) {
        Some(day) => day,
        None => panic!("2018-01-01 is a valid date"),
    }
}

/// One OHLCV bar from the UDF feed (`ts` is Unix milliseconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CryptoBar {
    pub ts_ms: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Latest ticker snapshot (prices in the pair's quote unit as published by the feed).
#[derive(Debug, Clone, PartialEq)]
pub struct CryptoTicker {
    pub last: Option<f64>,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub open: Option<f64>,
    pub previous_close: Option<f64>,
    pub base_volume: Option<f64>,
    /// Wire unit for monetary fields: `toman` (UDF-scale) or `rial` (orderbook-scale).
    pub price_unit: PriceUnit,
}

/// Whether wire prices are Toman or Rial before display scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceUnit {
    /// Already Toman (IRT); convert to Rial with ×10 before display helpers.
    Toman,
    /// Rial (IRR); use display helpers directly.
    Rial,
    /// Foreign quote (e.g. USDT); no IRR/IRT scaling.
    Quote,
}

/// One order-book side level `(price, volume)`.
pub type BookLevel = (f64, f64);

/// Parsed pair (`BTC`, `IRT`) from `BTC-IRT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub base: String,
    pub quote: String,
}

impl Pair {
    /// Parse `BTC-IRT` / `btc-usdt`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let upper = raw.trim().to_ascii_uppercase();
        let (base, quote) = upper.split_once('-')?;
        let base_ok =
            (2..=10).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_alphanumeric());
        if !base_ok || !matches!(quote, "IRT" | "USDT" | "RLS") {
            return None;
        }
        Some(Self {
            base: base.to_owned(),
            quote: quote.to_owned(),
        })
    }

    #[must_use]
    pub fn is_rial_quote(&self) -> bool {
        RIAL_QUOTES.contains(&self.quote.as_str())
    }

    /// UDF symbol id (`BTCIRT` / `BTCTMN` / `BTCUSDT`).
    #[must_use]
    pub fn udf_symbol(&self, exchange: CryptoExchange) -> String {
        let suffix = if self.is_rial_quote() {
            exchange.rial_udf_suffix()
        } else {
            self.quote.as_str()
        };
        format!("{}{suffix}", self.base)
    }

    /// Nobitex `/market/stats` key (`btc-rls` / `btc-usdt`).
    #[must_use]
    pub fn nobitex_stats_key(&self) -> String {
        let quote = if self.is_rial_quote() {
            "rls".to_owned()
        } else {
            self.quote.to_ascii_lowercase()
        };
        format!("{}-{quote}", self.base.to_ascii_lowercase())
    }
}

/// UDF resolution token for a timeframe.
fn udf_resolution(timeframe: &str) -> Result<&'static str, YfError> {
    match timeframe {
        "1d" => Ok("D"),
        "1h" => Ok("60"),
        "1m" => Ok("1"),
        other => Err(YfError::Unsupported(format!(
            "unsupported crypto timeframe: {other}"
        ))),
    }
}

/// Paged UDF OHLCV, ascending by timestamp.
///
/// # Errors
/// Unsupported timeframe, transport failures, or an empty/invalid feed.
pub async fn ohlcv(
    client: &YfClient,
    pair: &str,
    since: Option<NaiveDate>,
    timeframe: &str,
) -> Result<Vec<CryptoBar>, YfError> {
    let parsed =
        Pair::parse(pair).ok_or_else(|| YfError::InvalidParams(format!("bad pair: {pair}")))?;
    let exchange = client.crypto_exchange();
    let resolution = udf_resolution(timeframe)?;
    let mut url = client.crypto_base().join(exchange.udf_path())?;
    let symbol = parsed.udf_symbol(exchange);
    let since_sec = since
        .unwrap_or_else(default_since)
        .and_hms_opt(0, 0, 0)
        .map_or(0, |dt| dt.and_utc().timestamp());
    let mut to = Utc::now().timestamp();
    let mut rows = Vec::new();

    while to >= since_sec {
        {
            let mut qp = url.query_pairs_mut();
            qp.clear();
            qp.append_pair("symbol", &symbol)
                .append_pair("resolution", resolution)
                .append_pair("from", &since_sec.to_string())
                .append_pair("to", &to.to_string());
        }
        let payload: UdfHistory = get_json(client, &url).await?;
        if payload.s != "ok" || payload.t.is_empty() {
            break;
        }
        let first = payload.t[0];
        if first > to {
            break;
        }
        let page = zip_bars(&payload)?;
        rows.splice(0..0, page);
        to = first - 1;
    }
    Ok(rows)
}

#[derive(Debug, Deserialize)]
struct UdfHistory {
    s: String,
    #[serde(default)]
    t: Vec<i64>,
    #[serde(default)]
    o: Vec<f64>,
    #[serde(default)]
    h: Vec<f64>,
    #[serde(default)]
    l: Vec<f64>,
    #[serde(default)]
    c: Vec<f64>,
    #[serde(default)]
    v: Vec<f64>,
}

fn zip_bars(payload: &UdfHistory) -> Result<Vec<CryptoBar>, YfError> {
    let n = payload.t.len();
    if payload.o.len() != n
        || payload.h.len() != n
        || payload.l.len() != n
        || payload.c.len() != n
        || payload.v.len() != n
    {
        return Err(YfError::InvalidData(
            "crypto UDF history arrays have mismatched lengths".into(),
        ));
    }
    Ok((0..n)
        .map(|i| CryptoBar {
            ts_ms: payload.t[i].saturating_mul(1000),
            open: payload.o[i],
            high: payload.h[i],
            low: payload.l[i],
            close: payload.c[i],
            volume: payload.v[i],
        })
        .collect())
}

/// Latest ticker for `pair`.
///
/// # Errors
/// Unknown pair on the configured exchange, or transport / parse failures.
pub async fn ticker(client: &YfClient, pair: &str) -> Result<CryptoTicker, YfError> {
    let parsed =
        Pair::parse(pair).ok_or_else(|| YfError::InvalidParams(format!("bad pair: {pair}")))?;
    match client.crypto_exchange() {
        CryptoExchange::Nobitex => nobitex_ticker(client, &parsed).await,
        CryptoExchange::Wallex => wallex_ticker(client, &parsed).await,
    }
}

async fn nobitex_ticker(client: &YfClient, pair: &Pair) -> Result<CryptoTicker, YfError> {
    let url = client.crypto_base().join("market/stats")?;
    let payload: Value = get_json(client, &url).await?;
    let key = pair.nobitex_stats_key();
    let stats = payload
        .get("stats")
        .and_then(|s| s.get(&key))
        .ok_or_else(|| {
            YfError::NotFound(format!("{} not listed on nobitex", pair_display(pair)))
        })?;
    // Nobitex `*-rls` stats are Rial (same unit as /v3/orderbook).
    let unit = if pair.is_rial_quote() {
        PriceUnit::Rial
    } else {
        PriceUnit::Quote
    };
    Ok(CryptoTicker {
        last: num_field(stats, &["latest", "last"]),
        bid: num_field(stats, &["bestBuy", "bid"]),
        ask: num_field(stats, &["bestSell", "ask"]),
        high: num_field(stats, &["dayHigh", "high"]),
        low: num_field(stats, &["dayLow", "low"]),
        open: num_field(stats, &["dayOpen", "open"]),
        previous_close: num_field(stats, &["dayClose", "previousClose"]),
        base_volume: num_field(stats, &["volumeSrc", "baseVolume", "volume"]),
        price_unit: unit,
    })
}

async fn wallex_ticker(client: &YfClient, pair: &Pair) -> Result<CryptoTicker, YfError> {
    let url = client.crypto_base().join("v1/markets")?;
    let payload: Value = get_json(client, &url).await?;
    let symbol = format!(
        "{}{}",
        pair.base,
        if pair.is_rial_quote() {
            "TMN"
        } else {
            &pair.quote
        }
    );
    let markets = payload
        .get("result")
        .and_then(|r| r.get("symbols"))
        .or_else(|| payload.get("result"))
        .or_else(|| payload.get("symbols"));
    let row = match markets {
        Some(Value::Array(items)) => items.iter().find(|item| {
            item.get("symbol")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(&symbol))
        }),
        Some(Value::Object(map)) => map
            .get(&symbol)
            .or_else(|| map.get(&symbol.to_ascii_uppercase())),
        _ => None,
    }
    .ok_or_else(|| YfError::NotFound(format!("{} not listed on wallex", pair_display(pair))))?;

    // Wallex quotes TMN pairs in Toman (same as its UDF feed).
    let unit = if pair.is_rial_quote() {
        PriceUnit::Toman
    } else {
        PriceUnit::Quote
    };
    let stats = row.get("stats").unwrap_or(row);
    Ok(CryptoTicker {
        last: num_field(stats, &["lastPrice", "last", "bidPrice"]),
        bid: num_field(stats, &["bidPrice", "bid"]),
        ask: num_field(stats, &["askPrice", "ask"]),
        high: num_field(stats, &["highPrice", "high24h", "high"]),
        low: num_field(stats, &["lowPrice", "low24h", "low"]),
        open: num_field(stats, &["openPrice", "open"]),
        previous_close: num_field(stats, &["previousPrice", "previousClose"]),
        base_volume: num_field(stats, &["volume", "baseVolume", "quoteVolume"]),
        price_unit: unit,
    })
}

/// Nobitex depth (Wallex uses the same shape when pointed at a compatible mock).
///
/// Prices for Rial quotes are **Rial** on the wire (Python divides by 10 for Toman).
///
/// # Errors
/// Transport / parse failures.
pub async fn orderbook(
    client: &YfClient,
    pair: &str,
    depth: usize,
) -> Result<(Vec<BookLevel>, Vec<BookLevel>), YfError> {
    let parsed =
        Pair::parse(pair).ok_or_else(|| YfError::InvalidParams(format!("bad pair: {pair}")))?;
    let exchange = client.crypto_exchange();
    let url = match exchange {
        CryptoExchange::Nobitex => client
            .crypto_base()
            .join(&format!("v3/orderbook/{}", parsed.udf_symbol(exchange)))?,
        CryptoExchange::Wallex => {
            let mut u = client.crypto_base().join("v1/depth")?;
            u.query_pairs_mut()
                .append_pair("symbol", &parsed.udf_symbol(exchange));
            u
        }
    };
    let payload: Value = get_json(client, &url).await?;
    let bids = levels_from(
        payload
            .get("bids")
            .or_else(|| payload.pointer("/result/bids")),
        depth,
    );
    let asks = levels_from(
        payload
            .get("asks")
            .or_else(|| payload.pointer("/result/asks")),
        depth,
    );
    Ok((bids, asks))
}

fn levels_from(value: Option<&Value>, depth: usize) -> Vec<BookLevel> {
    let Some(Value::Array(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let (p, q) = match row {
                Value::Array(cells) if cells.len() >= 2 => {
                    (num_value(&cells[0])?, num_value(&cells[1])?)
                }
                Value::Object(map) => (
                    num_value(map.get("price").or_else(|| map.get("p"))?)?,
                    num_value(map.get("quantity").or_else(|| map.get("q"))?)?,
                ),
                _ => return None,
            };
            Some((p, q))
        })
        .take(depth)
        .collect()
}

fn num_field(obj: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| obj.get(k).and_then(num_value))
}

fn num_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.replace(',', "").parse().ok(),
        _ => None,
    }
}

fn pair_display(pair: &Pair) -> String {
    format!("{}-{}", pair.base, pair.quote)
}

/// Convert a wire price into Rial when the feed uses Toman for Rial quotes.
#[must_use]
pub fn to_rial(amount: f64, unit: PriceUnit) -> f64 {
    match unit {
        PriceUnit::Toman => amount * 10.0,
        PriceUnit::Rial | PriceUnit::Quote => amount,
    }
}

/// UTC midnight of the bar's UTC calendar day (Python floors daily crypto bars).
#[must_use]
pub fn daily_ts(ts_ms: i64) -> DateTime<Utc> {
    let instant = DateTime::from_timestamp_millis(ts_ms)
        .or_else(|| DateTime::from_timestamp(0, 0))
        .unwrap_or_else(Utc::now);
    instant
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map_or_else(Utc::now, |n| n.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pairs_and_udf_ids() {
        let btc = Pair::parse("btc-irt").unwrap();
        assert_eq!(btc.udf_symbol(CryptoExchange::Nobitex), "BTCIRT");
        assert_eq!(btc.udf_symbol(CryptoExchange::Wallex), "BTCTMN");
        assert_eq!(btc.nobitex_stats_key(), "btc-rls");
        assert!(Pair::parse("BTC-EUR").is_none());
    }

    #[test]
    fn toman_to_rial_scale() {
        assert_eq!(to_rial(100.0, PriceUnit::Toman), 1_000.0);
        assert_eq!(to_rial(100.0, PriceUnit::Rial), 100.0);
    }
}
