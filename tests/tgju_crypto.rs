//! Offline TGJU and Nobitex crypto coverage.

mod common;

use common::{load_fixture, mock_json_body, mock_text, setup_client, setup_client_with_currency};
use httpmock::Method::GET;
use httpmock::MockServer;
use rust_decimal::Decimal;
use yfinance_ir_rs::{
    DataSource, DisplayCurrency, InstrumentKind, Interval, Range, Ticker, YfError,
};

#[tokio::test]
async fn tgju_usd_history_maps_ohlc_column_order() {
    let server = MockServer::start();
    mock_json_body(
        &server,
        "/indicator/summary-table-data/price_dollar_rl",
        r#"{"draw":"1","data":[["2,266,000","2,265,600","2,303,200","2,302,750","","","2026/09/20","1405/06/29"]]}"#,
    );
    let client = setup_client(&server);
    let candles = Ticker::new(&client, "USD")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("usd history");
    assert_eq!(candles.len(), 1);
    let c = &candles[0];
    assert_eq!(*c.ohlc.open.as_decimal(), Decimal::from(2_266_000));
    assert_eq!(*c.ohlc.low.as_decimal(), Decimal::from(2_265_600));
    assert_eq!(*c.ohlc.high.as_decimal(), Decimal::from(2_303_200));
    assert_eq!(*c.ohlc.close.as_decimal(), Decimal::from(2_302_750));
    assert!(c.volume.is_none());
}

#[tokio::test]
async fn tgju_falls_back_to_profile_chart_when_summary_is_empty() {
    let server = MockServer::start();
    mock_json_body(
        &server,
        "/indicator/summary-table-data/price_dollar_rl",
        r#"{"draw":"1","data":[]}"#,
    );
    mock_text(
        &server,
        "/profile/price_dollar_rl",
        "text/html",
        "<html><script>chartData: [[1600000000000, 250000],[1600086400000, 260000]]</script></html>",
    );
    let client = setup_client(&server);
    let candles = Ticker::new(&client, "USD")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("profile fallback");
    assert_eq!(candles.len(), 2);
    assert_eq!(*candles[0].ohlc.close.as_decimal(), Decimal::from(250_000));
    assert_eq!(
        *candles[0].ohlc.open.as_decimal(),
        *candles[0].ohlc.high.as_decimal()
    );
}

#[tokio::test]
async fn tgju_fixture_history_and_info_are_populated() {
    let server = MockServer::start();
    mock_json_body(
        &server,
        "/indicator/summary-table-data/price_dollar_rl",
        &load_fixture("tgju_summary_usd.json"),
    );
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, "USD");
    let history = ticker
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("fixture history");
    // Captured fixture is the first ~400 ascending rows from 2011, not a rolling year.
    assert!(history.len() > 100, "got {}", history.len());
    let info = ticker.info().await.expect("info");
    assert_eq!(info.quote_type, InstrumentKind::Currency);
    assert_eq!(info.exchange.as_deref(), Some("TGJU"));
    assert!(info.regular_market_price.is_some());
}

#[tokio::test]
async fn tgju_display_currency_scales_rial_to_toman() {
    let server = MockServer::start();
    mock_json_body(
        &server,
        "/indicator/summary-table-data/price_dollar_rl",
        r#"{"data":[["1000","900","1100","1050","","","2026/01/02","1404/10/12"]]}"#,
    );
    let client = setup_client_with_currency(&server, DisplayCurrency::Irt);
    let candles = Ticker::new(&client, "USD")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("irt history");
    assert_eq!(*candles[0].ohlc.close.as_decimal(), Decimal::from(105));
}

#[tokio::test]
async fn crypto_udf_history_pages_and_scales_toman_to_rial() {
    let server = MockServer::start();
    // First answer is the latest window; the next request ends before `t[0]` so paging stops.
    server.mock(|when, then| {
        when.method(GET).path("/market/udf/history");
        then.status(200)
            .header("content-type", "application/json")
            .body(load_fixture("nobitex_udf_btcirr.json"));
    });

    let client = setup_client(&server);
    let candles = Ticker::new(&client, "BTC-IRT")
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("btc history");
    // UDF closes are Toman: 110/105/115 → Rial 1100/1050/1150 under default IRR display.
    assert!(candles.len() >= 3);
    let last = candles.last().expect("non-empty");
    assert_eq!(*last.ohlc.close.as_decimal(), Decimal::from(1_150));
}

#[tokio::test]
async fn crypto_quote_and_orderbook_use_nobitex_rest() {
    let server = MockServer::start();
    mock_json_body(
        &server,
        "/market/stats",
        &load_fixture("nobitex_stats.json"),
    );
    mock_json_body(
        &server,
        "/v3/orderbook/BTCIRT",
        &load_fixture("nobitex_orderbook_btcirr.json"),
    );
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, "BTC-IRT");

    let quote = ticker.quote().await.expect("quote");
    assert_eq!(quote.kind, InstrumentKind::Crypto);
    // stats latest "1150" is Rial → IRR display keeps 1150
    assert_eq!(quote.regular_market_price, Some(Decimal::from(1_150)));

    let book = ticker.orderbook().await.expect("book");
    assert_eq!(book.levels.len(), 2);
    assert_eq!(book.levels[0].bid_price, Some(Decimal::from(11_500)));
    assert_eq!(book.levels[0].ask_price, Some(Decimal::from(11_600)));
    assert!(book.levels[1].ask_price.is_none());
}

#[tokio::test]
async fn crypto_rejects_unsupported_intervals() {
    let server = MockServer::start();
    let client = setup_client(&server);
    let err = Ticker::new(&client, "BTC-IRT")
        .history(Some(Range::M1), Some(Interval::I5m), false)
        .await
        .expect_err("5m unsupported");
    assert!(matches!(err, YfError::Unsupported(_)), "{err:?}");
}

#[tokio::test]
async fn resolve_reports_sources() {
    let server = MockServer::start();
    let client = setup_client(&server);
    let usd = Ticker::new(&client, "usd").instrument().await.expect("usd");
    assert_eq!(usd.source, DataSource::Tgju);
    let btc = Ticker::new(&client, "btc-irt")
        .instrument()
        .await
        .expect("btc");
    assert_eq!(btc.source, DataSource::Crypto);
}
