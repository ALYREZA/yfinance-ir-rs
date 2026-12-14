//! Offline TSETMC daily history vertical slice.

mod common;

use chrono::{TimeZone, Utc};
use common::{encode_segment, mock_tsetmc_json, setup_tsetmc_client};
use httpmock::MockServer;
use yfinance_ir_rs::{HistoryBuilder, Interval, Range, Ticker};

const FOLAD_INS: &str = "46348559193224090";
const FOLAD_SYMBOL: &str = "فولاد";

fn mock_folad_stack(server: &MockServer, with_closing_info: bool) {
    let search_path = format!(
        "/Instrument/GetInstrumentSearch/{}",
        encode_segment(FOLAD_SYMBOL)
    );
    mock_tsetmc_json(server, &search_path, "tsetmc_search_folad.json");
    mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentIdentity/{FOLAD_INS}"),
        "tsetmc_identity_folad.json",
    );
    if with_closing_info {
        mock_tsetmc_json(
            server,
            &format!("/ClosingPrice/GetClosingPriceInfo/{FOLAD_INS}"),
            "tsetmc_closingprice_info_folad.json",
        );
    }
    mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetClosingPriceDailyList/{FOLAD_INS}/0"),
        "tsetmc_daily_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetPriceAdjustList/{FOLAD_INS}"),
        "tsetmc_adjust_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentShareChange/{FOLAD_INS}"),
        "tsetmc_sharechange_folad.json",
    );
}

#[tokio::test]
async fn resolve_and_history_folad_from_fixtures() {
    let server = MockServer::start();
    mock_folad_stack(&server, true);

    let client = setup_tsetmc_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);

    let history = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .interval(Interval::D1)
        .auto_adjust(true)
        .actions(true)
        .fetch_full()
        .await
        .expect("history");

    assert!(
        !history.candles.is_empty(),
        "expected candles from daily fixture"
    );
    assert!(
        history.candles.windows(2).all(|w| w[0].ts <= w[1].ts),
        "candles must be chronological"
    );

    let first = &history.candles[0];
    assert_eq!(first.currency.code(), "IRR");
    assert!(*first.ohlc.close.as_decimal() > rust_decimal::Decimal::ZERO);

    let via_ticker = ticker
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("ticker history");
    assert_eq!(via_ticker.len(), history.candles.len());
}

#[tokio::test]
async fn history_between_filters_end_exclusive() {
    let server = MockServer::start();
    mock_folad_stack(&server, false);

    let client = setup_tsetmc_client(&server);
    let start = Utc.with_ymd_and_hms(2025, 6, 1, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2025, 7, 1, 0, 0, 0).unwrap();

    let candles = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .between(start, end)
        .auto_adjust(false)
        .actions(false)
        .fetch()
        .await
        .expect("between history");

    assert_ne!(candles.len(), 0);
    assert!(candles.iter().all(|c| c.ts >= start && c.ts < end));
}

#[test]
fn normalize_matches_python_rules() {
    use yfinance_ir_rs::normalize;
    assert_eq!(normalize(" فولاد "), "فولاد");
    assert_eq!(normalize("مباركه"), "مبارکه");
}
