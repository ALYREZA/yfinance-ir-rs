//! Candle requests for each world venue.
//!
//! Paths and query names follow the public REST APIs those venues document (the same
//! ones `DegenView` calls). A venue that does not publish an interval returns
//! [`YfError::Unsupported`] rather than a rolled-up substitute.

use chrono::{DateTime, Utc};
use paft::market::requests::history::Interval;
use reqwest::header::HeaderMap;
use serde_json::{Value, json};

use super::bars::{Bar, Layout, history, num, parse_row, rows_in, seg, span, whole};
use super::http::{get_value, header, missing_key, post_value};
use super::symbol::currency_of;
use crate::core::{YfClient, YfError};
use crate::history::Window;
use crate::resolve::{DataSource, ResolvedInstrument};

const MAX_PAGES: usize = 40;

pub(super) async fn fetch(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    interval: Interval,
    window: Window,
    now: DateTime<Utc>,
) -> Result<paft::market::responses::history::HistoryResponse, YfError> {
    let (start, end) = span(window, now);
    let perpetual = instrument.market == "perpetual";
    let bars = match instrument.source {
        DataSource::Binance => {
            binance(
                client,
                &instrument.ins_code,
                perpetual,
                interval,
                start,
                end,
            )
            .await?
        }
        DataSource::Mexc => {
            array_venue(
                client,
                mexc_url(&instrument.ins_code, interval, start, end)?,
                Layout::Ohlcv { seconds: false },
                start,
                end,
                1000,
            )
            .await?
        }
        DataSource::Bybit => {
            bybit(
                client,
                &instrument.ins_code,
                perpetual,
                interval,
                start,
                end,
            )
            .await?
        }
        DataSource::Bitget => {
            bitget(
                client,
                &instrument.ins_code,
                perpetual,
                interval,
                start,
                end,
            )
            .await?
        }
        DataSource::Okx => okx(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Kraken => kraken(client, &instrument.ins_code, interval, start).await?,
        DataSource::Coinbase => {
            coinbase(client, &instrument.ins_code, interval, start, end).await?
        }
        DataSource::KuCoin => kucoin(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Gate => gate(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Bitvavo => bitvavo(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Bitstamp => {
            bitstamp(client, &instrument.ins_code, interval, start, end).await?
        }
        DataSource::Hyperliquid => {
            hyperliquid(client, &instrument.ins_code, interval, start, end).await?
        }
        DataSource::CoinGecko => {
            coingecko(client, &instrument.ins_code, interval, start, end).await?
        }
        DataSource::DexScreener => dex(client, &instrument.ins_code, interval).await?,
        DataSource::CryptoCap => {
            crypto_cap(client, &instrument.ins_code, interval, start, end).await?
        }
        DataSource::Yahoo => yahoo(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Alpaca => alpaca(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Moex => moex(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Oanda => oanda(client, &instrument.ins_code, interval).await?,
        DataSource::Biquote => biquote(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::Polymarket => polymarket(client, &instrument.ins_code, interval, start).await?,
        DataSource::Kalshi => kalshi(client, &instrument.ins_code, interval, start, end).await?,
        DataSource::CoinMarketCap => cmc_gauge(client, &instrument.ins_code, interval).await?,
        _ => {
            return Err(YfError::Unsupported(format!(
                "history is not available from {}",
                instrument.source.label()
            )));
        }
    };
    history(
        &bars,
        currency_of(instrument.source, &instrument.ins_code),
        start,
        end,
    )
}

fn unsupported(source: DataSource, interval: Interval) -> YfError {
    YfError::Unsupported(format!(
        "{interval:?} is not a native interval on {}",
        source.label()
    ))
}

fn token(
    interval: Interval,
    table: &[(Interval, &'static str)],
    source: DataSource,
) -> Result<&'static str, YfError> {
    table
        .iter()
        .find(|(item, _)| *item == interval)
        .map(|(_, token)| *token)
        .ok_or_else(|| unsupported(source, interval))
}

struct PageSpec {
    layout: Layout,
    pointer: &'static str,
    newest_first: bool,
    start: i64,
    end: i64,
    limit: usize,
}

async fn array_venue(
    client: &YfClient,
    first: String,
    layout: Layout,
    start: i64,
    end: i64,
    limit: usize,
) -> Result<Vec<Bar>, YfError> {
    pages(
        client,
        |_| first.clone(),
        PageSpec {
            layout,
            pointer: "",
            newest_first: false,
            start,
            end,
            limit,
        },
    )
    .await
}

async fn pages<F>(client: &YfClient, url_at: F, spec: PageSpec) -> Result<Vec<Bar>, YfError>
where
    F: Fn(i64) -> String,
{
    let PageSpec {
        layout,
        pointer,
        newest_first,
        start,
        end,
        limit,
    } = spec;
    let mut collected = Vec::new();
    let mut cursor = end;
    for _ in 0..MAX_PAGES {
        let value = get_value(client, &url_at(cursor), HeaderMap::new()).await?;
        let mut page = rows_in(&value, pointer, layout)?;
        if newest_first {
            page.reverse();
        }
        let full = page.len() >= limit;
        page.retain(|bar| bar.ts_ms < end);
        let Some(oldest) = page.iter().map(|bar| bar.ts_ms).min() else {
            break;
        };
        if oldest == cursor {
            break;
        }
        let reached_start = oldest <= start;
        collected.extend(page.into_iter().filter(|bar| bar.ts_ms >= start));
        if !full || reached_start {
            break;
        }
        cursor = oldest;
    }
    collected.sort_by_key(|bar| bar.ts_ms);
    collected.dedup_by_key(|bar| bar.ts_ms);
    Ok(collected)
}

fn binance_interval(interval: Interval) -> Result<&'static str, YfError> {
    token(
        interval,
        &[
            (Interval::I1s, "1s"),
            (Interval::I1m, "1m"),
            (Interval::I3m, "3m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1h"),
            (Interval::I2h, "2h"),
            (Interval::I4h, "4h"),
            (Interval::I6h, "6h"),
            (Interval::I8h, "8h"),
            (Interval::I12h, "12h"),
            (Interval::D1, "1d"),
            (Interval::W1, "1w"),
            (Interval::M1, "1M"),
        ],
        DataSource::Binance,
    )
}

async fn binance(
    client: &YfClient,
    symbol: &str,
    perpetual: bool,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = binance_interval(interval)?;
    let host = if perpetual {
        "https://fapi.binance.com/fapi/v1/klines"
    } else {
        "https://api.binance.com/api/v3/klines"
    };
    let symbol = seg(symbol);
    pages(
        client,
        move |cursor| {
            format!("{host}?symbol={symbol}&interval={interval}&endTime={cursor}&limit=1000")
        },
        PageSpec {
            layout: Layout::Ohlcv { seconds: false },
            pointer: "",
            newest_first: false,
            start,
            end,
            limit: 1000,
        },
    )
    .await
}

fn mexc_url(symbol: &str, interval: Interval, start: i64, end: i64) -> Result<String, YfError> {
    let interval = match interval {
        Interval::I1h => "60m",
        Interval::W1 => "1W",
        other => binance_interval(other).map_err(|_| unsupported(DataSource::Mexc, other))?,
    };
    Ok(format!(
        "https://api.mexc.com/api/v3/klines?symbol={}&interval={interval}&startTime={start}&endTime={end}&limit=1000",
        seg(symbol)
    ))
}

async fn bybit(
    client: &YfClient,
    symbol: &str,
    perpetual: bool,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1"),
            (Interval::I3m, "3"),
            (Interval::I5m, "5"),
            (Interval::I15m, "15"),
            (Interval::I30m, "30"),
            (Interval::I1h, "60"),
            (Interval::I2h, "120"),
            (Interval::I4h, "240"),
            (Interval::I6h, "360"),
            (Interval::I12h, "720"),
            (Interval::D1, "D"),
            (Interval::W1, "W"),
            (Interval::M1, "M"),
        ],
        DataSource::Bybit,
    )?;
    let category = if perpetual { "linear" } else { "spot" };
    let symbol = seg(symbol);
    let value_pages = pages(
        client,
        move |cursor| {
            format!(
                "https://api.bybit.com/v5/market/kline?category={category}&symbol={symbol}&interval={interval}&end={cursor}&limit=1000"
            )
        },
        PageSpec {
            layout: Layout::Ohlcv { seconds: false },
            pointer: "/result/list",
            newest_first: true,
            start,
            end,
            limit: 1000,
        },
    )
    .await?;
    Ok(value_pages)
}

async fn bitget(
    client: &YfClient,
    symbol: &str,
    perpetual: bool,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let granularity = if perpetual {
        token(
            interval,
            &[
                (Interval::I1m, "1m"),
                (Interval::I5m, "5m"),
                (Interval::I15m, "15m"),
                (Interval::I30m, "30m"),
                (Interval::I1h, "1H"),
                (Interval::I4h, "4H"),
                (Interval::I6h, "6H"),
                (Interval::I12h, "12H"),
                (Interval::D1, "1D"),
                (Interval::W1, "1W"),
                (Interval::M1, "1M"),
            ],
            DataSource::Bitget,
        )?
    } else {
        token(
            interval,
            &[
                (Interval::I1m, "1min"),
                (Interval::I5m, "5min"),
                (Interval::I15m, "15min"),
                (Interval::I30m, "30min"),
                (Interval::I1h, "1h"),
                (Interval::I4h, "4h"),
                (Interval::I6h, "6h"),
                (Interval::I12h, "12h"),
                (Interval::D1, "1day"),
                (Interval::W1, "1week"),
                (Interval::M1, "1M"),
            ],
            DataSource::Bitget,
        )?
    };
    let symbol = seg(symbol);
    let url = if perpetual {
        format!(
            "https://api.bitget.com/api/v2/mix/market/candles?symbol={symbol}&granularity={granularity}&productType=USDT-FUTURES&limit=200&endTime={end}"
        )
    } else {
        format!(
            "https://api.bitget.com/api/v2/spot/market/candles?symbol={symbol}&granularity={granularity}&limit=200&endTime={end}"
        )
    };
    // One page: Bitget's history endpoint is capped per call and pages with a different route.
    let value = get_value(client, &url, HeaderMap::new()).await?;
    check_code(&value, "00000", DataSource::Bitget)?;
    let mut bars = rows_in(&value, "/data", Layout::Ohlcv { seconds: false })?;
    bars.retain(|bar| (start..end).contains(&bar.ts_ms));
    let _ = start;
    Ok(bars)
}

async fn okx(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let bar = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1H"),
            (Interval::I4h, "4H"),
            (Interval::I6h, "6H"),
            (Interval::I12h, "12H"),
            (Interval::D1, "1D"),
            (Interval::W1, "1W"),
            (Interval::M1, "1M"),
        ],
        DataSource::Okx,
    )?;
    let symbol = seg(symbol);
    pages(
        client,
        move |cursor| {
            format!(
                "https://www.okx.com/api/v5/market/history-candles?instId={symbol}&bar={bar}&after={cursor}&limit=300"
            )
        },
        PageSpec {
            layout: Layout::Ohlcv { seconds: false },
            pointer: "/data",
            newest_first: true,
            start,
            end,
            limit: 100,
        },
    )
    .await
}

async fn kraken(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
) -> Result<Vec<Bar>, YfError> {
    let minutes = token(
        interval,
        &[
            (Interval::I1m, "1"),
            (Interval::I5m, "5"),
            (Interval::I15m, "15"),
            (Interval::I30m, "30"),
            (Interval::I1h, "60"),
            (Interval::I4h, "240"),
            (Interval::D1, "1440"),
            (Interval::W1, "10080"),
        ],
        DataSource::Kraken,
    )?;
    let since = start / 1000;
    let url = format!(
        "https://api.kraken.com/0/public/OHLC?pair={}&interval={minutes}&since={since}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    if value
        .pointer("/error")
        .and_then(Value::as_array)
        .is_some_and(|errors| !errors.is_empty())
    {
        return Err(YfError::InvalidData(format!(
            "Kraken refused {symbol}: {}",
            value["error"]
        )));
    }
    let result = value
        .get("result")
        .and_then(Value::as_object)
        .ok_or_else(|| YfError::InvalidData("Kraken OHLC had no result".into()))?;
    let rows = result
        .iter()
        .find(|(key, _)| key.as_str() != "last")
        .and_then(|(_, rows)| rows.as_array())
        .ok_or_else(|| YfError::InvalidData("Kraken OHLC had no rows".into()))?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            item.as_array()
                .and_then(|values| parse_row(values, Layout::Ohlcv { seconds: true }))
        })
        .collect())
}

async fn coinbase(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let granularity = token(
        interval,
        &[
            (Interval::I1m, "60"),
            (Interval::I5m, "300"),
            (Interval::I15m, "900"),
            (Interval::I1h, "3600"),
            (Interval::I6h, "21600"),
            (Interval::D1, "86400"),
        ],
        DataSource::Coinbase,
    )?;
    let url = format!(
        "https://api.exchange.coinbase.com/products/{}/candles?granularity={granularity}&start={}&end={}",
        seg(symbol),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let mut bars = rows_in(&value, "", Layout::Coinbase)?;
    bars.reverse();
    Ok(bars)
}

async fn kucoin(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let kind = token(
        interval,
        &[
            (Interval::I1m, "1min"),
            (Interval::I5m, "5min"),
            (Interval::I15m, "15min"),
            (Interval::I30m, "30min"),
            (Interval::I1h, "1hour"),
            (Interval::I4h, "4hour"),
            (Interval::D1, "1day"),
            (Interval::W1, "1week"),
        ],
        DataSource::KuCoin,
    )?;
    let url = format!(
        "https://api.kucoin.com/api/v1/market/candles?symbol={}&type={kind}&startAt={}&endAt={}",
        seg(symbol),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    if value.get("code").and_then(Value::as_str) != Some("200000") {
        return Err(YfError::InvalidData(format!(
            "KuCoin refused the candle request: {}",
            value
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
        )));
    }
    let mut bars = rows_in(&value, "/data", Layout::Kucoin)?;
    bars.reverse();
    Ok(bars)
}

async fn gate(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1h"),
            (Interval::I4h, "4h"),
            (Interval::I8h, "8h"),
            (Interval::D1, "1d"),
            (Interval::W1, "7d"),
        ],
        DataSource::Gate,
    )?;
    let url = format!(
        "https://api.gateio.ws/api/v4/spot/candlesticks?currency_pair={}&interval={interval}&from={}&to={}",
        seg(symbol),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    rows_in(&value, "", Layout::Gate)
}

async fn bitvavo(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1h"),
            (Interval::I2h, "2h"),
            (Interval::I4h, "4h"),
            (Interval::I6h, "6h"),
            (Interval::I8h, "8h"),
            (Interval::I12h, "12h"),
            (Interval::D1, "1d"),
        ],
        DataSource::Bitvavo,
    )?;
    let url = format!(
        "https://api.bitvavo.com/v2/{}/candles?interval={interval}&start={start}&end={end}&limit=1000",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    rows_in(&value, "", Layout::Ohlcv { seconds: false })
}

async fn bitstamp(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let step = token(
        interval,
        &[
            (Interval::I1m, "60"),
            (Interval::I3m, "180"),
            (Interval::I5m, "300"),
            (Interval::I15m, "900"),
            (Interval::I30m, "1800"),
            (Interval::I1h, "3600"),
            (Interval::I2h, "7200"),
            (Interval::I4h, "14400"),
            (Interval::I6h, "21600"),
            (Interval::D1, "86400"),
        ],
        DataSource::Bitstamp,
    )?;
    let url = format!(
        "https://www.bitstamp.net/api/v2/ohlc/{}/?step={step}&limit=1000&start={}&end={}",
        seg(&symbol.to_ascii_lowercase()),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let rows = value
        .pointer("/data/ohlc")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Bitstamp OHLC had no data.ohlc".into()))?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            Some(Bar {
                ts_ms: whole(num(item.get("timestamp")?)? * 1000.0)?,
                open: num(item.get("open")?)?,
                high: num(item.get("high")?)?,
                low: num(item.get("low")?)?,
                close: num(item.get("close")?)?,
                volume: item.get("volume").and_then(num),
            })
        })
        .collect())
}

async fn hyperliquid(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I3m, "3m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1h"),
            (Interval::I2h, "2h"),
            (Interval::I4h, "4h"),
            (Interval::I8h, "8h"),
            (Interval::I12h, "12h"),
            (Interval::D1, "1d"),
            (Interval::W1, "1w"),
            (Interval::M1, "1M"),
        ],
        DataSource::Hyperliquid,
    )?;
    let body = json!({
        "type": "candleSnapshot",
        "req": { "coin": symbol, "interval": interval, "startTime": start, "endTime": end }
    });
    let value = post_value(
        client,
        "https://api.hyperliquid.xyz/info",
        &body,
        HeaderMap::new(),
    )
    .await?;
    let rows = value.as_array().ok_or_else(|| {
        YfError::InvalidData("Hyperliquid candleSnapshot was not an array".into())
    })?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            Some(Bar {
                ts_ms: whole(num(item.get("t")?)?)?,
                open: num(item.get("o")?)?,
                high: num(item.get("h")?)?,
                low: num(item.get("l")?)?,
                close: num(item.get("c")?)?,
                volume: item.get("v").and_then(num),
            })
        })
        .collect())
}

async fn coingecko(
    client: &YfClient,
    coin: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let days = ((end - start) / 86_400_000).clamp(1, 365);
    let url = format!(
        "https://api.coingecko.com/api/v3/coins/{}/market_chart?vs_currency=usd&days={days}",
        seg(coin)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let prices = value
        .pointer("/prices")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("CoinGecko market_chart had no prices".into()))?;
    let samples: Vec<(i64, f64)> = prices
        .iter()
        .filter_map(|row| {
            let row = row.as_array()?;
            Some((whole(num(row.first()?)?)?, num(row.get(1)?)?))
        })
        .filter(|(ts, _)| (start..end).contains(ts))
        .collect();
    Ok(bucket_samples(&samples, interval_ms(interval)?))
}

fn interval_ms(interval: Interval) -> Result<i64, YfError> {
    Ok(match interval {
        Interval::I5m => 300_000,
        Interval::I15m => 900_000,
        Interval::I30m => 1_800_000,
        Interval::I1h => 3_600_000,
        Interval::I4h => 14_400_000,
        Interval::D1 => 86_400_000,
        other => return Err(unsupported(DataSource::CoinGecko, other)),
    })
}

fn bucket_samples(samples: &[(i64, f64)], width: i64) -> Vec<Bar> {
    let mut bars = Vec::new();
    let mut bucket: Option<(i64, f64, f64, f64, f64)> = None;
    for &(ts, price) in samples {
        let open_ts = ts - ts.rem_euclid(width);
        match &mut bucket {
            Some((start, open, high, low, close)) if *start == open_ts => {
                *high = high.max(price);
                *low = low.min(price);
                *close = price;
            }
            slot => {
                if let Some((start, open, high, low, close)) = slot.take() {
                    bars.push(Bar {
                        ts_ms: start,
                        open,
                        high,
                        low,
                        close,
                        volume: None,
                    });
                }
                *slot = Some((open_ts, price, price, price, price));
            }
        }
    }
    if let Some((start, open, high, low, close)) = bucket {
        bars.push(Bar {
            ts_ms: start,
            open,
            high,
            low,
            close,
            volume: None,
        });
    }
    bars
}

async fn dex(client: &YfClient, symbol: &str, interval: Interval) -> Result<Vec<Bar>, YfError> {
    let (network, pool) = symbol
        .split_once('/')
        .ok_or_else(|| YfError::InvalidParams("DEXSCREENER symbols are network/pool".into()))?;
    let (frame, aggregate) = match interval {
        Interval::I1m => ("minute", "1"),
        Interval::I5m => ("minute", "5"),
        Interval::I15m => ("minute", "15"),
        Interval::I1h => ("hour", "1"),
        Interval::I4h => ("hour", "4"),
        Interval::D1 => ("day", "1"),
        other => return Err(unsupported(DataSource::DexScreener, other)),
    };
    let url = format!(
        "https://api.geckoterminal.com/api/v2/networks/{}/pools/{}/ohlcv/{frame}?aggregate={aggregate}&limit=1000&currency=usd",
        seg(network),
        seg(pool)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let mut bars = rows_in(
        &value,
        "/data/attributes/ohlcv_list",
        Layout::Ohlcv { seconds: true },
    )?;
    bars.reverse();
    Ok(bars)
}

async fn crypto_cap(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let step = match interval {
        Interval::I5m => "5m",
        Interval::I1h => "1h",
        Interval::D1 => "1d",
        other => return Err(unsupported(DataSource::CryptoCap, other)),
    };
    let url = format!(
        "https://api.coinmarketcap.com/data-api/v3/global-metrics/quotes/historical?format=chart_altcoin&interval={step}&timeStart={}&timeEnd={}",
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let mut readings = cap_readings(&value)?;
    if symbol == "USDT.D" {
        let tether = tether_caps(client, step, start, end).await?;
        for reading in &mut readings {
            let cap = tether
                .iter()
                .rev()
                .find(|(ts, _)| *ts <= reading.ts_ms)
                .map(|(_, cap)| *cap);
            reading.close = match (cap, reading.close) {
                (Some(tether_cap), total) if total > 0.0 => tether_cap / total * 100.0,
                _ => continue,
            };
            reading.open = reading.close;
            reading.high = reading.close;
            reading.low = reading.close;
        }
        readings.retain(|bar| bar.close.is_finite());
    }
    Ok(readings
        .into_iter()
        .map(|reading| reading.into_bar(symbol))
        .collect())
}

struct CapReading {
    ts_ms: i64,
    total: f64,
    alt: f64,
    btc_d: f64,
    eth_d: f64,
    close: f64,
    open: f64,
    high: f64,
    low: f64,
}

impl CapReading {
    fn into_bar(self, symbol: &str) -> Bar {
        let value = match symbol {
            "TOTAL" => self.total,
            "TOTAL2" => self.alt,
            "TOTAL3" => self.total * (1.0 - self.btc_d / 100.0 - self.eth_d / 100.0),
            "BTC.D" => self.btc_d,
            "ETH.D" => self.eth_d,
            "USDT.D" => self.close,
            _ => f64::NAN,
        };
        Bar {
            ts_ms: self.ts_ms,
            open: value,
            high: value,
            low: value,
            close: value,
            volume: None,
        }
    }
}

fn cap_readings(value: &Value) -> Result<Vec<CapReading>, YfError> {
    let rows = value
        .pointer("/data/quotes")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("crypto-cap history had no data.quotes".into()))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let quote = row.pointer("/quote/0")?;
            let ts = chrono::DateTime::parse_from_rfc3339(row.get("timestamp")?.as_str()?)
                .ok()?
                .timestamp_millis();
            let total = num(quote.get("totalMarketCap")?)?;
            Some(CapReading {
                ts_ms: ts,
                total,
                alt: num(quote.get("altcoinMarketCap")?)?,
                btc_d: num(row.get("btcDominance")?)?,
                eth_d: row.get("ethDominance").and_then(num).unwrap_or(0.0),
                close: total,
                open: total,
                high: total,
                low: total,
            })
        })
        .collect())
}

async fn tether_caps(
    client: &YfClient,
    step: &str,
    start: i64,
    end: i64,
) -> Result<Vec<(i64, f64)>, YfError> {
    let url = format!(
        "https://api.coinmarketcap.com/data-api/v3/cryptocurrency/historical?id=825&convertId=2781&interval={step}&timeStart={}&timeEnd={}",
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let rows = value
        .pointer("/data/quotes")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Tether history had no quotes".into()))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let quote = row.get("quote")?;
            let stamp = quote
                .get("timestamp")
                .or_else(|| row.get("timeClose"))?
                .as_str()?;
            let ts = chrono::DateTime::parse_from_rfc3339(stamp)
                .ok()?
                .timestamp_millis();
            Some((ts, num(quote.get("marketCap")?)?))
        })
        .collect())
}

async fn yahoo(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I2m, "2m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I30m, "30m"),
            (Interval::I1h, "1h"),
            (Interval::I90m, "90m"),
            (Interval::D1, "1d"),
            (Interval::D5, "5d"),
            (Interval::W1, "1wk"),
            (Interval::M1, "1mo"),
            (Interval::M3, "3mo"),
        ],
        DataSource::Yahoo,
    )?;
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?interval={interval}&period1={}&period2={}",
        seg(symbol),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let result = value
        .pointer("/chart/result/0")
        .ok_or_else(|| YfError::NotFound(format!("Yahoo has no chart for {symbol}")))?;
    let times = result
        .pointer("/timestamp")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            YfError::MissingData(format!("Yahoo chart for {symbol} had no timestamps"))
        })?;
    let quote = result.pointer("/indicators/quote/0").ok_or_else(|| {
        YfError::MissingData(format!("Yahoo chart for {symbol} had no quote arrays"))
    })?;
    let mut bars = Vec::new();
    for (index, stamp) in times.iter().enumerate() {
        let Some(ts) = num(stamp).and_then(whole) else {
            continue;
        };
        let at = |name: &str| quote.pointer(&format!("/{name}/{index}")).and_then(num);
        let (Some(open), Some(high), Some(low), Some(close)) =
            (at("open"), at("high"), at("low"), at("close"))
        else {
            continue;
        };
        bars.push(Bar {
            ts_ms: ts.saturating_mul(1000),
            open,
            high,
            low,
            close,
            volume: at("volume"),
        });
    }
    Ok(bars)
}

async fn alpaca(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let timeframe = token(
        interval,
        &[
            (Interval::I1m, "1Min"),
            (Interval::I5m, "5Min"),
            (Interval::I15m, "15Min"),
            (Interval::I30m, "30Min"),
            (Interval::I1h, "1Hour"),
            (Interval::I4h, "4Hour"),
            (Interval::D1, "1Day"),
            (Interval::W1, "1Week"),
            (Interval::M1, "1Month"),
        ],
        DataSource::Alpaca,
    )?;
    let mut headers = HeaderMap::new();
    let key = client
        .alpaca_key_id()
        .ok_or_else(|| missing_key("Alpaca key id"))?;
    let secret = client
        .alpaca_secret()
        .ok_or_else(|| missing_key("Alpaca secret"))?;
    let (name, value) = header("apca-api-key-id", key)?;
    headers.insert(name, value);
    let (name, value) = header("apca-api-secret-key", secret)?;
    headers.insert(name, value);
    let start_rfc = DateTime::<Utc>::from_timestamp_millis(start)
        .ok_or_else(|| YfError::InvalidParams("history start is out of range".into()))?
        .to_rfc3339();
    let end_rfc = DateTime::<Utc>::from_timestamp_millis(end)
        .ok_or_else(|| YfError::InvalidParams("history end is out of range".into()))?
        .to_rfc3339();
    let url = format!(
        "https://data.alpaca.markets/v2/stocks/{}/bars?timeframe={timeframe}&start={start_rfc}&end={end_rfc}&limit=10000&adjustment=split",
        seg(symbol)
    );
    let value = get_value(client, &url, headers).await?;
    let rows = value
        .pointer("/bars")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::MissingData(format!("Alpaca returned no bars for {symbol}")))?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            let ts = chrono::DateTime::parse_from_rfc3339(item.get("t")?.as_str()?)
                .ok()?
                .timestamp_millis();
            Some(Bar {
                ts_ms: ts,
                open: num(item.get("o")?)?,
                high: num(item.get("h")?)?,
                low: num(item.get("l")?)?,
                close: num(item.get("c")?)?,
                volume: item.get("v").and_then(num),
            })
        })
        .collect())
}

async fn moex(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1"),
            (Interval::I10m, "10"),
            (Interval::I1h, "60"),
            (Interval::D1, "24"),
            (Interval::W1, "7"),
            (Interval::M1, "31"),
        ],
        DataSource::Moex,
    )?;
    let from = DateTime::<Utc>::from_timestamp_millis(start).map_or_else(
        || "2000-01-01".into(),
        |dt| dt.format("%Y-%m-%d").to_string(),
    );
    let till = DateTime::<Utc>::from_timestamp_millis(end).map_or_else(
        || "2100-01-01".into(),
        |dt| dt.format("%Y-%m-%d").to_string(),
    );
    let url = format!(
        "https://iss.moex.com/iss/engines/stock/markets/shares/securities/{}/candles.json?iss.meta=off&interval={interval}&from={from}&till={till}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let columns = value
        .pointer("/candles/columns")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("MOEX candles had no columns".into()))?;
    let data = value
        .pointer("/candles/data")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("MOEX candles had no data".into()))?;
    let index = |name: &str| {
        columns
            .iter()
            .position(|column| column.as_str() == Some(name))
    };
    let (Some(begin), Some(open), Some(high), Some(low), Some(close)) = (
        index("begin"),
        index("open"),
        index("high"),
        index("low"),
        index("close"),
    ) else {
        return Err(YfError::InvalidData(
            "MOEX candle columns were incomplete".into(),
        ));
    };
    let volume = index("volume");
    Ok(data
        .iter()
        .filter_map(|row| {
            let row = row.as_array()?;
            let stamp = row.get(begin)?.as_str()?;
            let ts = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S")
                .ok()?
                .and_utc()
                .timestamp_millis();
            Some(Bar {
                ts_ms: ts,
                open: num(row.get(open)?)?,
                high: num(row.get(high)?)?,
                low: num(row.get(low)?)?,
                close: num(row.get(close)?)?,
                volume: volume.and_then(|idx| row.get(idx).and_then(num)),
            })
        })
        .collect())
}

async fn oanda(client: &YfClient, symbol: &str, interval: Interval) -> Result<Vec<Bar>, YfError> {
    let granularity = token(
        interval,
        &[
            (Interval::I5s, "S5"),
            (Interval::I1m, "M1"),
            (Interval::I5m, "M5"),
            (Interval::I15m, "M15"),
            (Interval::I30m, "M30"),
            (Interval::I1h, "H1"),
            (Interval::I4h, "H4"),
            (Interval::D1, "D"),
            (Interval::W1, "W"),
            (Interval::M1, "M"),
        ],
        DataSource::Oanda,
    )?;
    let token = client
        .oanda_token()
        .ok_or_else(|| missing_key("Oanda token"))?;
    let host = if client.oanda_practice() {
        "https://api-fxpractice.oanda.com"
    } else {
        "https://api-fxtrade.oanda.com"
    };
    let mut headers = HeaderMap::new();
    let (name, value) = header("authorization", &format!("Bearer {token}"))?;
    headers.insert(name, value);
    let url = format!(
        "{host}/v3/instruments/{}/candles?price=M&granularity={granularity}&count=500",
        seg(symbol)
    );
    let value = get_value(client, &url, headers).await?;
    let rows = value
        .pointer("/candles")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Oanda candles were missing".into()))?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            if item.get("complete").and_then(Value::as_bool) == Some(false) {
                return None;
            }
            let mid = item.get("mid")?;
            let ts = chrono::DateTime::parse_from_rfc3339(item.get("time")?.as_str()?)
                .ok()?
                .timestamp_millis();
            Some(Bar {
                ts_ms: ts,
                open: num(mid.get("o")?)?,
                high: num(mid.get("h")?)?,
                low: num(mid.get("l")?)?,
                close: num(mid.get("c")?)?,
                volume: item.get("volume").and_then(num),
            })
        })
        .collect())
}

async fn biquote(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let interval = token(
        interval,
        &[
            (Interval::I1m, "1m"),
            (Interval::I5m, "5m"),
            (Interval::I15m, "15m"),
            (Interval::I1h, "1h"),
            (Interval::I4h, "4h"),
            (Interval::D1, "1d"),
            (Interval::W1, "1w"),
        ],
        DataSource::Biquote,
    )?;
    let url = format!(
        "https://biquote.io/api/{}/ohlc?interval={interval}&limit=1000",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let rows = value
        .as_array()
        .or_else(|| value.pointer("/ohlc").and_then(Value::as_array))
        .ok_or_else(|| YfError::InvalidData("biquote OHLC was not an array".into()))?;
    let mut bars = Vec::new();
    for item in rows {
        let Some(bar) = biquote_bar(item) else {
            continue;
        };
        if (start..end).contains(&bar.ts_ms) {
            bars.push(bar);
        }
    }
    bars.sort_by_key(|bar| bar.ts_ms);
    Ok(bars)
}

fn biquote_bar(item: &Value) -> Option<Bar> {
    if let Some(row) = item.as_array() {
        return parse_row(row, Layout::Ohlcv { seconds: false })
            .or_else(|| parse_row(row, Layout::Ohlcv { seconds: true }));
    }
    let ts = item
        .get("timestamp")
        .or_else(|| item.get("time"))
        .and_then(|stamp| {
            stamp
                .as_str()
                .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
                .map(|dt| dt.timestamp_millis())
                .or_else(|| num(stamp).and_then(whole))
        })?;
    Some(Bar {
        ts_ms: ts,
        open: num(item.get("open").or_else(|| item.get("o"))?)?,
        high: num(item.get("high").or_else(|| item.get("h"))?)?,
        low: num(item.get("low").or_else(|| item.get("l"))?)?,
        close: num(item.get("close").or_else(|| item.get("c"))?)?,
        volume: item.get("volume").or_else(|| item.get("v")).and_then(num),
    })
}

async fn polymarket(
    client: &YfClient,
    token: &str,
    interval: Interval,
    start: i64,
) -> Result<Vec<Bar>, YfError> {
    let (window, bucket) = match interval {
        Interval::I1m => ("1d", 60),
        Interval::I5m => ("1d", 300),
        Interval::I1h => ("1w", 3600),
        Interval::D1 => ("max", 86_400),
        other => return Err(unsupported(DataSource::Polymarket, other)),
    };
    let url = format!(
        "https://data-api.polymarket.com/v2/prices-history?tokenId={}&interval={window}&bucketSeconds={bucket}",
        seg(token)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let rows = value
        .get("history")
        .or_else(|| value.get("data"))
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Polymarket prices-history had no points".into()))?;
    Ok(rows
        .iter()
        .filter_map(|item| {
            let ts = num(item.get("t")?)?;
            let price = num(item.get("p")?)?;
            let ts_ms = if ts < 10_000_000_000.0 {
                ts * 1000.0
            } else {
                ts
            };
            Some(Bar {
                ts_ms: whole(ts_ms)?,
                open: price,
                high: price,
                low: price,
                close: price,
                volume: None,
            })
        })
        .filter(|bar| bar.ts_ms >= start)
        .collect())
}

async fn kalshi(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
    start: i64,
    end: i64,
) -> Result<Vec<Bar>, YfError> {
    let period = token(
        interval,
        &[
            (Interval::I1m, "1"),
            (Interval::I1h, "60"),
            (Interval::D1, "1440"),
        ],
        DataSource::Kalshi,
    )?;
    let (series, market) = symbol
        .split_once('/')
        .ok_or_else(|| YfError::InvalidParams("KALSHI symbols are SERIES/TICKER".into()))?;
    let url = format!(
        "https://external-api.kalshi.com/trade-api/v2/series/{}/markets/{}/candlesticks?start_ts={}&end_ts={}&period_interval={period}",
        seg(series),
        seg(market),
        start / 1000,
        end / 1000
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let rows = value
        .pointer("/candlesticks")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Kalshi candlesticks were missing".into()))?;
    Ok(rows.iter().filter_map(kalshi_bar).collect())
}

fn kalshi_bar(item: &Value) -> Option<Bar> {
    let ts = num(item.get("end_period_ts")?)? * 1000.0;
    let price = item.get("price")?;
    let read = |name: &str| -> Option<f64> {
        if let Some(text) = price.get(format!("{name}_dollars")).and_then(Value::as_str) {
            return text.parse().ok();
        }
        let raw = num(price.get(name)?)?;
        Some(if raw > 1.5 { raw / 100.0 } else { raw })
    };
    Some(Bar {
        ts_ms: whole(ts)?,
        open: read("open")?,
        high: read("high")?,
        low: read("low")?,
        close: read("close")?,
        volume: item.get("volume").and_then(num),
    })
}

async fn cmc_gauge(
    client: &YfClient,
    symbol: &str,
    interval: Interval,
) -> Result<Vec<Bar>, YfError> {
    if interval != Interval::D1 {
        return Err(unsupported(DataSource::CoinMarketCap, interval));
    }
    let key = client
        .coinmarketcap_key()
        .ok_or_else(|| missing_key("CoinMarketCap API key"))?;
    let mut headers = HeaderMap::new();
    let (name, value) = header("x-cmc_pro_api_key", key)?;
    headers.insert(name, value);
    let url = if symbol == "ALTCOIN_SEASON" {
        "https://pro-api.coinmarketcap.com/v1/altcoin-season-index/historical?timeframe=1y"
    } else {
        "https://pro-api.coinmarketcap.com/v3/fear-and-greed/historical?start=1&limit=500"
    };
    let value = get_value(client, url, headers).await?;
    if symbol == "ALTCOIN_SEASON" {
        let points = value
            .pointer("/data/points")
            .and_then(Value::as_array)
            .ok_or_else(|| YfError::InvalidData("altcoin season history had no points".into()))?;
        return Ok(points
            .iter()
            .filter_map(|point| gauge_bar(point, "altcoin_index"))
            .collect());
    }
    let points = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("fear and greed history had no data".into()))?;
    Ok(points
        .iter()
        .filter_map(|point| gauge_bar(point, "value"))
        .collect())
}

fn gauge_bar(point: &Value, field: &str) -> Option<Bar> {
    let ts = chrono::DateTime::parse_from_rfc3339(point.get("timestamp")?.as_str()?)
        .ok()?
        .timestamp_millis();
    let value = num(point.get(field)?)?;
    Some(Bar {
        ts_ms: ts,
        open: value,
        high: value,
        low: value,
        close: value,
        volume: None,
    })
}

fn check_code(value: &Value, expected: &str, source: DataSource) -> Result<(), YfError> {
    let code = value.get("code").and_then(Value::as_str).unwrap_or("");
    if code == expected {
        Ok(())
    } else {
        Err(YfError::InvalidData(format!(
            "{} refused the request ({code})",
            source.label()
        )))
    }
}
