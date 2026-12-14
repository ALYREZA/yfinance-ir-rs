//! Symbol search, multi-symbol downloads with partial failures, and resolver routing.

mod common;

use common::{
    FOLAD_INS, FOLAD_SYMBOL, TEDPIX_INS, TEDPIX_NAME, mock_folad, mock_tedpix, setup_client,
};
use httpmock::MockServer;
use yfinance_ir_rs::{
    DataSource, DownloadBuilder, DownloadConcurrency, InstrumentKind, Range, SearchBuilder,
    YfError, resolve,
};

#[tokio::test]
async fn search_lists_unique_instruments() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let response = SearchBuilder::new(&client, FOLAD_SYMBOL)
        .fetch()
        .await
        .expect("search");
    assert_ne!(response.results.len(), 0);
    assert!(response.results.len() <= 10);
    let folad = response
        .results
        .iter()
        .find(|r| r.ins_code == FOLAD_INS)
        .expect("فولاد in results");
    assert_eq!(folad.symbol, FOLAD_SYMBOL);
    let mut codes: Vec<&str> = response
        .results
        .iter()
        .map(|r| r.ins_code.as_str())
        .collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), response.results.len());

    let limited = SearchBuilder::new(&client, FOLAD_SYMBOL)
        .max_results(1)
        .fetch()
        .await
        .expect("search");
    assert_eq!(limited.results.len(), 1);

    let err = SearchBuilder::new(&client, "  ")
        .fetch()
        .await
        .expect_err("empty");
    assert!(matches!(err, YfError::InvalidParams(_)));
}

#[tokio::test]
async fn download_keeps_successes_and_reports_failures() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_tedpix(&server);
    let client = setup_client(&server);

    let response = DownloadBuilder::new(&client)
        .symbols([FOLAD_SYMBOL, "BTC-IRT", TEDPIX_NAME, "USD", FOLAD_SYMBOL])
        .range(Range::Max)
        .concurrency(DownloadConcurrency::new(2).unwrap())
        .run()
        .await
        .expect("partial download");

    let ok: Vec<&str> = response.entries.iter().map(|e| e.symbol.as_str()).collect();
    assert_eq!(
        ok,
        [FOLAD_SYMBOL, TEDPIX_NAME],
        "requested order, duplicates dropped"
    );
    assert!(
        response
            .entries
            .iter()
            .all(|e| !e.history.candles.is_empty())
    );

    let failed: Vec<&str> = response
        .failures
        .iter()
        .map(|f| f.symbol.as_str())
        .collect();
    assert_eq!(failed, ["BTC-IRT", "USD"]);
    assert!(
        response
            .failures
            .iter()
            .all(|f| matches!(f.error, YfError::Unsupported(_)))
    );
    assert!(response.get("BTC-IRT").is_none());

    let err = DownloadBuilder::new(&client)
        .run()
        .await
        .expect_err("no symbols");
    assert!(matches!(err, YfError::InvalidParams(_)), "{err:?}");
    assert!(DownloadConcurrency::new(0).is_err());
}

#[tokio::test]
async fn resolver_routes_each_provider() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_tedpix(&server);
    let client = setup_client(&server);

    let folad = resolve(&client, " فولاد ").await.expect("symbol");
    assert_eq!(
        (folad.ins_code.as_str(), folad.kind, folad.source),
        (FOLAD_INS, InstrumentKind::Equity, DataSource::Tsetmc)
    );
    let by_code = resolve(&client, FOLAD_INS).await.expect("InsCode");
    assert_eq!(by_code.symbol, FOLAD_SYMBOL);

    // filed with an Arabic kaf (شاخص كل); matched after normalization
    let index = resolve(&client, TEDPIX_NAME).await.expect("index");
    assert_eq!(
        (index.ins_code.as_str(), index.kind),
        (TEDPIX_INS, InstrumentKind::Index)
    );

    let cpi = resolve(&client, "cpi").await.expect("sci");
    assert_eq!(
        (cpi.kind, cpi.source),
        (InstrumentKind::Macro, DataSource::Sci)
    );

    for unsupported in ["BTC-IRT", "ETH-USDT", "USD", "sekee"] {
        let err = resolve(&client, unsupported).await.expect_err(unsupported);
        assert!(
            matches!(err, YfError::Unsupported(_)),
            "{unsupported}: {err:?}"
        );
    }
    let err = resolve(&client, "IRO1FOLD0009").await.expect_err("ISIN");
    assert!(matches!(err, YfError::NotFound(_)), "{err:?}");
}
