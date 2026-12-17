//! Latest prices for world venues.

use chrono::{DateTime, Utc};
use reqwest::header::HeaderMap;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::bars::{num, seg};
use super::http::{get_value, header, missing_key, post_value};
use super::symbol::currency_of;
use crate::core::{YfClient, YfError, currency_from_code, decimal_from_f64, u64_from_f64};
use crate::quote::{MarketState, Quote};
use crate::resolve::{DataSource, ResolvedInstrument};

pub(super) async fn fetch(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Quote, YfError> {
    let perpetual = instrument.market == "perpetual";
    let snap = match instrument.source {
        DataSource::Binance => binance(client, &instrument.ins_code, perpetual).await?,
        DataSource::Mexc => {
            binance_like(
                client,
                &format!(
                    "https://api.mexc.com/api/v3/ticker/24hr?symbol={}",
                    seg(&instrument.ins_code)
                ),
            )
            .await?
        }
        DataSource::Bybit => bybit(client, &instrument.ins_code, perpetual).await?,
        DataSource::Bitget => bitget(client, &instrument.ins_code, perpetual).await?,
        DataSource::Okx => okx(client, &instrument.ins_code).await?,
        DataSource::Kraken => kraken(client, &instrument.ins_code).await?,
        DataSource::Coinbase => coinbase(client, &instrument.ins_code).await?,
        DataSource::KuCoin => kucoin(client, &instrument.ins_code).await?,
        DataSource::Gate => gate(client, &instrument.ins_code).await?,
        DataSource::Bitvavo => {
            object_quote(
                client,
                &format!(
                    "https://api.bitvavo.com/v2/ticker/24h?market={}",
                    seg(&instrument.ins_code)
                ),
                "last",
                "open",
                "high",
                "low",
                "volume",
            )
            .await?
        }
        DataSource::Bitstamp => {
            object_quote(
                client,
                &format!(
                    "https://www.bitstamp.net/api/v2/ticker/{}/",
                    seg(&instrument.ins_code.to_ascii_lowercase())
                ),
                "last",
                "open",
                "high",
                "low",
                "volume",
            )
            .await?
        }
        DataSource::Hyperliquid => hyperliquid(client, &instrument.ins_code).await?,
        DataSource::CoinGecko => coingecko(client, &instrument.ins_code).await?,
        DataSource::DexScreener => dex(client, &instrument.ins_code).await?,
        DataSource::Yahoo => yahoo(client, &instrument.ins_code).await?,
        DataSource::Alpaca => alpaca(client, &instrument.ins_code).await?,
        DataSource::Moex => moex(client, &instrument.ins_code).await?,
        DataSource::Oanda => oanda(client, &instrument.ins_code).await?,
        DataSource::Biquote => biquote(client, &instrument.ins_code).await?,
        DataSource::Polymarket => polymarket(client, &instrument.ins_code).await?,
        DataSource::Kalshi => kalshi(client, &instrument.ins_code).await?,
        DataSource::CryptoCap | DataSource::CoinMarketCap => {
            return Err(YfError::Unsupported(format!(
                "quote a {} series with history; the index is a candle, not a ticker",
                instrument.source.label()
            )));
        }
        _ => {
            return Err(YfError::Unsupported(format!(
                "quotes are not available from {}",
                instrument.source.label()
            )));
        }
    };
    snap.into_quote(instrument)
}

struct Snap {
    last: Option<f64>,
    previous: Option<f64>,
    open: Option<f64>,
    high: Option<f64>,
    low: Option<f64>,
    volume: Option<f64>,
    quote_volume: Option<f64>,
    at_ms: Option<i64>,
    state: Option<MarketState>,
}

impl Snap {
    fn into_quote(self, instrument: &ResolvedInstrument) -> Result<Quote, YfError> {
        let currency = currency_from_code(currency_of(instrument.source, &instrument.ins_code))?;
        let money = |value: Option<f64>| value.and_then(decimal_from_f64);
        let last = money(self.last);
        let previous = money(self.previous);
        let (change, change_percent) = match (last, previous) {
            (Some(last), Some(previous)) => {
                let change = last - previous;
                let pct = (!previous.is_zero()).then(|| change / previous * Decimal::ONE_HUNDRED);
                (Some(change), pct)
            }
            _ => (None, None),
        };
        let when = self.at_ms.and_then(DateTime::<Utc>::from_timestamp_millis);
        Ok(Quote {
            symbol: instrument.symbol.clone(),
            long_name: None,
            ins_code: instrument.ins_code.clone(),
            kind: instrument.kind,
            currency: Some(currency),
            regular_market_price: last,
            close: last,
            previous_close: previous,
            open: money(self.open),
            day_high: money(self.high),
            day_low: money(self.low),
            change,
            change_percent,
            volume: self.volume.and_then(u64_from_f64),
            trade_count: None,
            trade_value: money(self.quote_volume),
            market_state: self.state,
            last_trade_date: when.map(|dt| dt.date_naive()),
            last_trade_time: when.map(|dt| dt.time()),
        })
    }
}

const fn snap(
    last: Option<f64>,
    open: Option<f64>,
    high: Option<f64>,
    low: Option<f64>,
    previous: Option<f64>,
    volume: Option<f64>,
) -> Snap {
    Snap {
        last,
        previous,
        open,
        high,
        low,
        volume,
        quote_volume: None,
        at_ms: None,
        state: None,
    }
}

fn field(value: &Value, name: &str) -> Option<f64> {
    value.get(name).and_then(num)
}

async fn binance(client: &YfClient, symbol: &str, perpetual: bool) -> Result<Snap, YfError> {
    let host = if perpetual {
        "https://fapi.binance.com/fapi/v1/ticker/24hr"
    } else {
        "https://api.binance.com/api/v3/ticker/24hr"
    };
    binance_like(client, &format!("{host}?symbol={}", seg(symbol))).await
}

async fn binance_like(client: &YfClient, url: &str) -> Result<Snap, YfError> {
    let value = get_value(client, url, HeaderMap::new()).await?;
    Ok(snap(
        field(&value, "lastPrice"),
        field(&value, "openPrice"),
        field(&value, "highPrice"),
        field(&value, "lowPrice"),
        field(&value, "prevClosePrice"),
        field(&value, "volume"),
    ))
}

async fn bybit(client: &YfClient, symbol: &str, perpetual: bool) -> Result<Snap, YfError> {
    let category = if perpetual { "linear" } else { "spot" };
    let url = format!(
        "https://api.bybit.com/v5/market/tickers?category={category}&symbol={}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .pointer("/result/list/0")
        .ok_or_else(|| YfError::NotFound(format!("Bybit has no ticker for {symbol}")))?;
    Ok(snap(
        field(row, "lastPrice"),
        None,
        field(row, "highPrice24h"),
        field(row, "lowPrice24h"),
        field(row, "prevPrice24h"),
        field(row, "volume24h"),
    ))
}

async fn bitget(client: &YfClient, symbol: &str, perpetual: bool) -> Result<Snap, YfError> {
    let url = if perpetual {
        format!(
            "https://api.bitget.com/api/v2/mix/market/ticker?productType=USDT-FUTURES&symbol={}",
            seg(symbol)
        )
    } else {
        format!(
            "https://api.bitget.com/api/v2/spot/market/tickers?symbol={}",
            seg(symbol)
        )
    };
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .pointer("/data/0")
        .or_else(|| value.pointer("/data"))
        .ok_or_else(|| YfError::NotFound(format!("Bitget has no ticker for {symbol}")))?;
    let row = if row.is_array() { &row[0] } else { row };
    Ok(snap(
        field(row, "lastPr"),
        field(row, "open"),
        field(row, "high24h"),
        field(row, "low24h"),
        None,
        field(row, "baseVolume").or_else(|| field(row, "baseVol")),
    ))
}

async fn okx(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://www.okx.com/api/v5/market/ticker?instId={}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .pointer("/data/0")
        .ok_or_else(|| YfError::NotFound(format!("OKX has no ticker for {symbol}")))?;
    Ok(snap(
        field(row, "last"),
        field(row, "open24h"),
        field(row, "high24h"),
        field(row, "low24h"),
        field(row, "sodUtc0"),
        field(row, "vol24h"),
    ))
}

async fn kraken(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://api.kraken.com/0/public/Ticker?pair={}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let result = value
        .get("result")
        .and_then(Value::as_object)
        .ok_or_else(|| YfError::NotFound(format!("Kraken has no ticker for {symbol}")))?;
    let row = result
        .values()
        .next()
        .ok_or_else(|| YfError::NotFound(format!("Kraken has no ticker for {symbol}")))?;
    let arr = |name: &str, index: usize| row.pointer(&format!("/{name}/{index}")).and_then(num);
    Ok(snap(
        arr("c", 0),
        arr("o", 0),
        arr("h", 1),
        arr("l", 1),
        None,
        arr("v", 1),
    ))
}

async fn coinbase(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://api.exchange.coinbase.com/products/{}/stats",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    Ok(snap(
        field(&value, "last"),
        field(&value, "open"),
        field(&value, "high"),
        field(&value, "low"),
        None,
        field(&value, "volume"),
    ))
}

async fn kucoin(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://api.kucoin.com/api/v1/market/stats?symbol={}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value.get("data").unwrap_or(&value);
    Ok(snap(
        field(row, "last"),
        None,
        field(row, "high"),
        field(row, "low"),
        None,
        field(row, "vol"),
    ))
}

async fn gate(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://api.gateio.ws/api/v4/spot/tickers?currency_pair={}",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .as_array()
        .and_then(|rows| rows.first())
        .ok_or_else(|| YfError::NotFound(format!("Gate.io has no ticker for {symbol}")))?;
    Ok(snap(
        field(row, "last"),
        None,
        field(row, "high_24h"),
        field(row, "low_24h"),
        None,
        field(row, "base_volume"),
    ))
}

async fn object_quote(
    client: &YfClient,
    url: &str,
    last: &str,
    open: &str,
    high: &str,
    low: &str,
    volume: &str,
) -> Result<Snap, YfError> {
    let row = get_value(client, url, HeaderMap::new()).await?;
    Ok(snap(
        field(&row, last),
        field(&row, open),
        field(&row, high),
        field(&row, low),
        None,
        field(&row, volume),
    ))
}

async fn hyperliquid(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let value = post_value(
        client,
        "https://api.hyperliquid.xyz/info",
        &json!({"type": "allMids"}),
        HeaderMap::new(),
    )
    .await?;
    let last = value
        .get(symbol)
        .and_then(num)
        .ok_or_else(|| YfError::NotFound(format!("Hyperliquid has no mid for {symbol}")))?;
    Ok(snap(Some(last), None, None, None, None, None))
}

async fn coingecko(client: &YfClient, coin: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies=usd&include_24hr_vol=true&include_24hr_change=true",
        seg(coin)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .get(coin)
        .ok_or_else(|| YfError::NotFound(format!("CoinGecko has no price for {coin}")))?;
    let last = field(row, "usd");
    let change = field(row, "usd_24h_change");
    let previous = match (last, change) {
        (Some(last), Some(change)) if (change + 100.0).abs() > f64::EPSILON => {
            Some(last / (1.0 + change / 100.0))
        }
        _ => None,
    };
    Ok(snap(
        last,
        None,
        None,
        None,
        previous,
        field(row, "usd_24h_vol"),
    ))
}

async fn dex(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let (network, pool) = symbol
        .split_once('/')
        .ok_or_else(|| YfError::InvalidParams("DEXSCREENER symbols are network/pool".into()))?;
    let url = format!("https://api.dexscreener.com/latest/dex/pairs/{network}/{pool}");
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .pointer("/pair")
        .or_else(|| value.pointer("/pairs/0"))
        .ok_or_else(|| YfError::NotFound(format!("DEXScreener has no pair {symbol}")))?;
    Ok(snap(
        field(row, "priceUsd"),
        None,
        None,
        None,
        None,
        row.pointer("/volume/h24").and_then(num),
    ))
}

async fn yahoo(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?interval=1d&range=5d",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let meta = value
        .pointer("/chart/result/0/meta")
        .ok_or_else(|| YfError::NotFound(format!("Yahoo has no quote for {symbol}")))?;
    Ok(snap(
        field(meta, "regularMarketPrice"),
        field(meta, "regularMarketOpen").or_else(|| field(meta, "chartPreviousClose")),
        field(meta, "regularMarketDayHigh"),
        field(meta, "regularMarketDayLow"),
        field(meta, "chartPreviousClose").or_else(|| field(meta, "previousClose")),
        field(meta, "regularMarketVolume"),
    ))
}

async fn alpaca(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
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
    let url = format!(
        "https://data.alpaca.markets/v2/stocks/{}/snapshot",
        seg(symbol)
    );
    let value = get_value(client, &url, headers).await?;
    Ok(snap(
        value.pointer("/latestTrade/p").and_then(num),
        value.pointer("/dailyBar/o").and_then(num),
        value.pointer("/dailyBar/h").and_then(num),
        value.pointer("/dailyBar/l").and_then(num),
        value.pointer("/prevDailyBar/c").and_then(num),
        value.pointer("/dailyBar/v").and_then(num),
    ))
}

async fn moex(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://iss.moex.com/iss/engines/stock/markets/shares/boards/TQBR/securities/{}.json?iss.meta=off&iss.only=marketdata,securities&securities.columns=SECID,PREVPRICE&marketdata.columns=SECID,LAST,OPEN,HIGH,LOW,VOLTODAY",
        seg(symbol)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let market = table_row(&value, "/marketdata")?;
    let security = table_row(&value, "/securities").unwrap_or_default();
    Ok(Snap {
        last: market.get("LAST").copied().flatten(),
        previous: security.get("PREVPRICE").copied().flatten(),
        open: market.get("OPEN").copied().flatten(),
        high: market.get("HIGH").copied().flatten(),
        low: market.get("LOW").copied().flatten(),
        volume: market.get("VOLTODAY").copied().flatten(),
        quote_volume: None,
        at_ms: None,
        state: None,
    })
}

fn table_row(
    value: &Value,
    pointer: &str,
) -> Result<std::collections::BTreeMap<String, Option<f64>>, YfError> {
    let columns = value
        .pointer(&format!("{pointer}/columns"))
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData(format!("MOEX {pointer} had no columns")))?;
    let row = value
        .pointer(&format!("{pointer}/data/0"))
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::NotFound("MOEX has no row for that security".into()))?;
    Ok(columns
        .iter()
        .zip(row.iter())
        .filter_map(|(column, cell)| Some((column.as_str()?.to_owned(), num(cell))))
        .collect())
}

async fn oanda(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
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
        "{host}/v3/instruments/{}/candles?price=M&granularity=D&count=2",
        seg(symbol)
    );
    let value = get_value(client, &url, headers).await?;
    let rows = value
        .pointer("/candles")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Oanda returned no daily candles".into()))?;
    let last = rows.last();
    let prev = rows.len().checked_sub(2).and_then(|index| rows.get(index));
    let mid = |item: &Value, name: &str| item.pointer(&format!("/mid/{name}")).and_then(num);
    Ok(snap(
        last.and_then(|item| mid(item, "c")),
        last.and_then(|item| mid(item, "o")),
        last.and_then(|item| mid(item, "h")),
        last.and_then(|item| mid(item, "l")),
        prev.and_then(|item| mid(item, "c")),
        last.and_then(|item| item.get("volume").and_then(num)),
    ))
}

async fn biquote(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let url = format!("https://biquote.io/api/latest?symbols={}", seg(symbol));
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let row = value
        .get(symbol)
        .or_else(|| value.as_object().and_then(|map| map.values().next()))
        .ok_or_else(|| YfError::NotFound(format!("biquote has no price for {symbol}")))?;
    let state = match row.get("marketState").and_then(Value::as_str) {
        Some("open") => Some(MarketState::Regular),
        Some("closed") => Some(MarketState::Halted),
        _ => None,
    };
    let mut priced = snap(field(row, "mid"), None, None, None, None, None);
    priced.state = state;
    priced.at_ms = row
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(|text| {
            DateTime::parse_from_rfc3339(text)
                .ok()
                .map(|dt| dt.timestamp_millis())
        });
    Ok(priced)
}

async fn polymarket(client: &YfClient, token: &str) -> Result<Snap, YfError> {
    let url = format!(
        "https://clob.polymarket.com/midpoint?token_id={}",
        seg(token)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    Ok(snap(field(&value, "mid"), None, None, None, None, None))
}

async fn kalshi(client: &YfClient, symbol: &str) -> Result<Snap, YfError> {
    let ticker = symbol.split_once('/').map_or(symbol, |(_, ticker)| ticker);
    let url = format!(
        "https://external-api.kalshi.com/trade-api/v2/markets/{}",
        seg(ticker)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let market = value.get("market").unwrap_or(&value);
    let last = market
        .get("last_price_dollars")
        .and_then(Value::as_str)
        .and_then(|text| text.parse().ok())
        .or_else(|| {
            field(market, "last_price").map(|cents| if cents > 1.5 { cents / 100.0 } else { cents })
        });
    Ok(snap(last, None, None, None, None, field(market, "volume")))
}
