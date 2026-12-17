//! Offline coverage for `VENUE:SYMBOL` history, quotes, books, caps, and gauges.

mod common;

use std::time::Duration;

use common::setup_client;
use httpmock::Method::GET;
use httpmock::MockServer;
use rust_decimal::Decimal;
use url::Url;
use yfinance_ir_rs::{
    DataSource, DisplayCurrency, Interval, Range, RetryConfig, Ticker, YfClient, YfClientBuilder,
    YfError, fear_greed, resolve, search,
};

fn world_client(server: &MockServer) -> YfClient {
    let base = Url::parse(&server.base_url()).expect("mock base");
    YfClientBuilder::default()
        .world_upstream(base)
        .coinmarketcap_key("test-key")
        .min_interval(Duration::ZERO)
        .retry_config(RetryConfig {
            enabled: false,
            ..RetryConfig::default()
        })
        .build()
        .expect("world client")
}

fn recent_ms() -> i64 {
    (chrono::Utc::now() - chrono::Duration::days(2)).timestamp_millis()
}

#[tokio::test]
async fn binance_spot_history_quote_and_book_keep_venue_currency() {
    let server = MockServer::start();
    let ts = recent_ms();
    server.mock(|when, then| {
        when.method(GET).path("/api/v3/klines");
        then.status(200)
            .body(format!(r#"[[{ts},"100.5","110","90","105","12.0"]]"#));
    });
    server.mock(|when, then| {
        when.method(GET).path("/api/v3/ticker/24hr");
        then.status(200).body(
            r#"{"lastPrice":"105","openPrice":"100","highPrice":"110","lowPrice":"90","prevClosePrice":"99","volume":"12"}"#,
        );
    });
    server.mock(|when, then| {
        when.method(GET).path("/api/v3/depth");
        then.status(200)
            .body(r#"{"bids":[["100.25","2"],["99","1.5"]],"asks":[["105.5","3"]]}"#);
    });
    let client = world_client(&server);
    let ticker = Ticker::new(&client, "BINANCE:BTCUSDT");
    let candles = ticker
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("binance history");
    assert_eq!(candles.len(), 1);
    assert_eq!(*candles[0].ohlc.close.as_decimal(), Decimal::new(1050, 1));
    assert_eq!(candles[0].currency.code().to_string(), "USDT");

    let quote = ticker.quote().await.expect("quote");
    assert_eq!(quote.regular_market_price, Some(Decimal::new(1050, 1)));
    assert_eq!(
        quote
            .currency
            .as_ref()
            .map(|c| c.code().to_string())
            .as_deref(),
        Some("USDT")
    );

    let book = ticker.orderbook().await.expect("book");
    assert_eq!(book.levels.len(), 2);
    assert_eq!(book.levels[0].bid_volume, Some(2));
    assert_eq!(book.levels[1].bid_volume, None);
    assert_eq!(book.levels[0].ask_volume, Some(3));
}

#[tokio::test]
async fn display_currency_does_not_scale_world_prices() {
    let server = MockServer::start();
    let ts = recent_ms();
    server.mock(|when, then| {
        when.method(GET).path("/api/v3/klines");
        then.status(200)
            .body(format!(r#"[[{ts},"100","100","100","100","1"]]"#));
    });
    let base = Url::parse(&server.base_url()).expect("base");
    let client = YfClientBuilder::default()
        .world_upstream(base)
        .display_currency(DisplayCurrency::Irt)
        .min_interval(Duration::ZERO)
        .retry_config(RetryConfig {
            enabled: false,
            ..RetryConfig::default()
        })
        .build()
        .expect("client");
    let candles = Ticker::new(&client, "BINANCE:ETHUSDT")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("history");
    assert_eq!(*candles[0].ohlc.close.as_decimal(), Decimal::from(100));
}

#[tokio::test]
async fn binance_perpetual_uses_the_futures_path() {
    let server = MockServer::start();
    let ts = recent_ms();
    let mock = server.mock(|when, then| {
        when.method(GET).path("/fapi/v1/klines");
        then.status(200)
            .body(format!(r#"[[{ts},"1","2","0.5","1.5","4"]]"#));
    });
    let client = world_client(&server);
    let candles = Ticker::new(&client, "BINANCE:BTCUSDT.P")
        .history(Some(Range::Max), Some(Interval::I1h), false)
        .await
        .expect("perp history");
    assert_eq!(candles.len(), 1);
    assert_eq!(*candles[0].ohlc.high.as_decimal(), Decimal::from(2));
    mock.assert();
}

#[tokio::test]
async fn unsupported_binance_interval_is_an_error() {
    let server = MockServer::start();
    let client = world_client(&server);
    let err = Ticker::new(&client, "BINANCE:BTCUSDT")
        .history(Some(Range::Max), Some(Interval::I5s), false)
        .await
        .expect_err("5s is not a binance interval");
    assert!(matches!(err, YfError::Unsupported(_)));
}

#[tokio::test]
async fn crypto_cap_total3_excludes_btc_and_eth_dominance() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/data-api/v3/global-metrics/quotes/historical");
        then.status(200).body(
            r#"{"data":{"quotes":[{"timestamp":"2026-12-15T00:00:00.000Z","btcDominance":60,"ethDominance":20,"quote":[{"totalMarketCap":100,"altcoinMarketCap":40}]}]}}"#,
        );
    });
    let client = world_client(&server);
    let candles = Ticker::new(&client, "CRYPTOCAP:TOTAL3")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("total3");
    assert_eq!(candles.len(), 1);
    assert_eq!(*candles[0].ohlc.close.as_decimal(), Decimal::from(20));
    assert_eq!(candles[0].currency.code().to_string(), "USD");
}

#[tokio::test]
async fn fear_greed_reads_the_latest_gauge() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET)
            .path("/v3/fear-and-greed/latest")
            .header("x-cmc_pro_api_key", "test-key");
        then.status(200).body(
            r#"{"data":{"value":42,"value_classification":"Fear","update_time":"2026-12-15T00:00:00.000Z"}}"#,
        );
    });
    let client = world_client(&server);
    let gauge = fear_greed(&client).await.expect("gauge");
    assert_eq!(gauge.name, "Fear & Greed");
    assert_eq!(gauge.value, Decimal::from(42));
    assert_eq!(gauge.classification.as_deref(), Some("Fear"));
}

#[tokio::test]
async fn fear_greed_requires_a_key() {
    let server = MockServer::start();
    let client = setup_client(&server);
    let err = fear_greed(&client).await.expect_err("missing key");
    assert!(matches!(err, YfError::InvalidParams(_)));
}

#[tokio::test]
async fn binance_search_returns_prefixed_symbols() {
    let server = MockServer::start();
    server.mock(|when, then| {
        when.method(GET).path("/api/v3/exchangeInfo");
        then.status(200).body(
            r#"{"symbols":[{"symbol":"BTCUSDT","baseAsset":"BTC","quoteAsset":"USDT"},{"symbol":"ETHUSDT","baseAsset":"ETH","quoteAsset":"USDT"}]}"#,
        );
    });
    let client = world_client(&server);
    let hits = search(&client, "BINANCE:BTC").await.expect("search");
    assert_eq!(hits.results.len(), 1);
    assert_eq!(hits.results[0].symbol, "BINANCE:BTCUSDT");
    assert_eq!(hits.results[0].source, DataSource::Binance);
}

#[tokio::test]
async fn world_prefix_resolves_without_network() {
    let server = MockServer::start();
    let client = world_client(&server);
    let instrument = resolve(&client, "YAHOO:AAPL").await.expect("resolve");
    assert_eq!(instrument.source, DataSource::Yahoo);
    assert_eq!(instrument.ins_code, "AAPL");
}
