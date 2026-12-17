//! `yfinance-rs`-shaped DX follow-ons: cache, `CallOptions`, diagnostics, batch quotes,
//! dividends / splits / meta, and `back_adjust`.

mod common;

use std::time::Duration;

use common::{
    FOLAD_INS, FOLAD_SYMBOL, TEDPIX_NAME, load_fixture, mock_folad, mock_tedpix, search_path,
    setup_client, setup_client_with_cache,
};
use httpmock::Method::GET;
use httpmock::MockServer;
use yfinance_ir_rs::{
    CacheMode, DataQuality, DownloadBuilder, HistoryBuilder, PriceBasis, QuotesBuilder, Range,
    RetryConfig, Ticker, YfError, quotes,
};

fn mock_folad_history_deps(server: &MockServer) {
    common::mock_tsetmc_json(
        server,
        &search_path(FOLAD_SYMBOL),
        "tsetmc_search_folad.json",
    );
    common::mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentIdentity/{FOLAD_INS}"),
        "tsetmc_identity_folad.json",
    );
    common::mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetPriceAdjustList/{FOLAD_INS}"),
        "tsetmc_adjust_folad.json",
    );
    common::mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentShareChange/{FOLAD_INS}"),
        "tsetmc_sharechange_folad.json",
    );
}

#[tokio::test]
async fn history_serves_from_cache_on_second_call() {
    let server = MockServer::start();
    mock_folad_history_deps(&server);

    let daily = server.mock(|when, then| {
        when.method(GET).path(format!(
            "/ClosingPrice/GetClosingPriceDailyList/{FOLAD_INS}/0"
        ));
        then.status(200)
            .header("content-type", "application/json")
            .body(load_fixture("tsetmc_daily_folad.json"));
    });

    let client = setup_client_with_cache(&server, Duration::from_secs(60));
    let builder = HistoryBuilder::new(&client, FOLAD_SYMBOL).range(Range::Max);

    let bars1 = builder.clone().fetch().await.expect("first history");
    daily.assert_calls(1);

    let bars2 = builder.fetch().await.expect("cached history");
    daily.assert_calls(1);

    assert_eq!(bars1.len(), bars2.len());
    assert_ne!(bars1.len(), 0);
}

#[tokio::test]
async fn history_cache_bypass_always_hits_network() {
    let server = MockServer::start();
    mock_folad_history_deps(&server);

    let daily = server.mock(|when, then| {
        when.method(GET).path(format!(
            "/ClosingPrice/GetClosingPriceDailyList/{FOLAD_INS}/0"
        ));
        then.status(200)
            .header("content-type", "application/json")
            .body(load_fixture("tsetmc_daily_folad.json"));
    });

    let client = setup_client_with_cache(&server, Duration::from_secs(60));
    let _ = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .cache_mode(CacheMode::Bypass)
        .fetch()
        .await
        .expect("bypass 1");
    let _ = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .cache_mode(CacheMode::Bypass)
        .fetch()
        .await
        .expect("bypass 2");
    daily.assert_calls(2);
}

#[tokio::test]
async fn download_strict_fails_on_symbol_error() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let err = DownloadBuilder::new(&client)
        .symbols([FOLAD_SYMBOL, "NOSUCH-SYM"])
        .range(Range::Max)
        .strict()
        .run()
        .await
        .expect_err("strict should fail");
    assert!(matches!(err, YfError::DataQuality(_)));
}

#[tokio::test]
async fn download_best_effort_reports_diagnostics() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let response = DownloadBuilder::new(&client)
        .symbols([FOLAD_SYMBOL, "NOSUCH-SYM"])
        .range(Range::Max)
        .data_quality(DataQuality::BestEffort)
        .run_with_diagnostics()
        .await
        .expect("partial");
    assert_eq!(response.data.entries.len(), 1);
    assert_eq!(response.data.failures.len(), 1);
    assert!(!response.is_lossless());
}

#[tokio::test]
async fn batch_quotes_returns_successes() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_tedpix(&server);
    let client = setup_client(&server);

    let out = QuotesBuilder::new(&client)
        .symbols([FOLAD_SYMBOL, TEDPIX_NAME])
        .fetch()
        .await
        .expect("quotes");
    assert_eq!(out.len(), 2);

    let via_fn = quotes(&client, [FOLAD_SYMBOL]).await.expect("quotes fn");
    assert_eq!(via_fn.len(), 1);
    assert_eq!(via_fn[0].symbol, FOLAD_SYMBOL);
}

#[tokio::test]
async fn ticker_dividends_splits_and_metadata() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);

    let actions = ticker.actions(Some(Range::Max)).await.expect("actions");
    assert_ne!(actions.len(), 0);

    let dividends = ticker.dividends(Some(Range::Max)).await.expect("divs");
    let splits = ticker.splits(Some(Range::Max)).await.expect("splits");
    assert_eq!(dividends.len() + splits.len(), actions.len());

    let meta = ticker
        .get_history_metadata(Some(Range::M6))
        .await
        .expect("meta");
    assert!(meta.is_some());
    assert_eq!(meta.unwrap().timezone, Some(chrono_tz::Asia::Tehran));
}

#[tokio::test]
async fn history_back_adjust_keeps_raw_close() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let auto = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .auto_adjust(true)
        .fetch_full()
        .await
        .expect("auto");
    let back = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .back_adjust(true)
        .fetch_full()
        .await
        .expect("back");

    assert_eq!(auto.candles.len(), back.candles.len());
    assert_ne!(back.candles.len(), 0);

    let last_auto = auto.candles.last().unwrap();
    let last_back = back.candles.last().unwrap();
    assert_eq!(
        last_back.ohlc.close,
        last_back.close_unadj.clone().expect("close_unadj")
    );
    assert_eq!(last_auto.ohlc.open, last_back.ohlc.open);
    assert_eq!(last_auto.ohlc.high, last_back.ohlc.high);
    assert_eq!(last_auto.ohlc.low, last_back.ohlc.low);

    let (_, _, _, close_basis) = back.price_basis.fields();
    assert!(matches!(close_basis, PriceBasis::Raw));
}

#[tokio::test]
async fn ticker_retry_policy_override_is_accepted() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL).retry_policy(Some(RetryConfig {
        enabled: false,
        max_retries: 0,
        ..RetryConfig::default()
    }));
    let quote = ticker.quote().await.expect("quote");
    assert_eq!(quote.symbol, FOLAD_SYMBOL);
}
