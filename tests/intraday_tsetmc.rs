//! Intraday bars rebuilt from a recorded فولاد trade feed (2024-09-30, first half hour),
//! compared against the Python reference's output (`scripts/python_golden.py`).

mod common;

use chrono::{TimeZone, Utc};
use chrono_tz::Asia::Tehran;
use common::{
    FOLAD_INS, FOLAD_SYMBOL, assert_close, load_golden, mock_json_body, mock_tsetmc_json,
    search_path, setup_client,
};
use httpmock::MockServer;
use rust_decimal::prelude::ToPrimitive;
use yfinance_ir_rs::{HistoryBuilder, Interval, Range, YfError};

fn mock_session(server: &MockServer) {
    mock_tsetmc_json(
        server,
        &search_path(FOLAD_SYMBOL),
        "tsetmc_search_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentIdentity/{FOLAD_INS}"),
        "tsetmc_identity_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetClosingPriceDailyList/{FOLAD_INS}/0"),
        "tsetmc_intraday_daily_folad.json",
    );
    mock_json_body(
        server,
        &format!("/ClosingPrice/GetClosingPriceInfo/{FOLAD_INS}"),
        r#"{"closingPriceInfo": {"dEven": 20240101, "zTotTran": 0}}"#,
    );
    mock_json_body(
        server,
        &format!("/ClosingPrice/GetPriceAdjustList/{FOLAD_INS}"),
        r#"{"priceAdjust": []}"#,
    );
    mock_json_body(
        server,
        &format!("/Instrument/GetInstrumentShareChange/{FOLAD_INS}"),
        r#"{"instrumentShareChange": []}"#,
    );
    mock_tsetmc_json(
        server,
        &format!("/Trade/GetTradeHistory/{FOLAD_INS}/20240930/false"),
        "tsetmc_trades_folad_20240930.json",
    );
}

#[tokio::test]
async fn trades_rebuild_bars_like_python() {
    let server = MockServer::start();
    mock_session(&server);
    let client = setup_client(&server);
    let start = Utc.with_ymd_and_hms(2024, 9, 30, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2024, 10, 1, 0, 0, 0).unwrap();

    for (interval, golden) in [
        (Interval::I1m, "folad_intraday_1m"),
        (Interval::I5m, "folad_intraday_5m"),
        (Interval::I15m, "folad_intraday_15m"),
    ] {
        let candles = HistoryBuilder::new(&client, FOLAD_SYMBOL)
            .between(start, end)
            .interval(interval)
            .fetch()
            .await
            .unwrap_or_else(|err| panic!("{golden}: {err}"));
        let g = load_golden(golden);
        let index: Vec<String> = g["index"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        let starts: Vec<String> = candles
            .iter()
            .map(|c| {
                c.ts.with_timezone(&Tehran)
                    .format("%Y-%m-%dT%H:%M:%S%:z")
                    .to_string()
            })
            .collect();
        assert_eq!(starts, index, "{golden}: bar starts");
        for (i, c) in candles.iter().enumerate() {
            let col = |name: &str| &g["columns"][name][i];
            let f = |p: &yfinance_ir_rs::PriceAmount| p.as_decimal().to_f64();
            assert_close(&format!("{golden}[{i}].Open"), f(&c.ohlc.open), col("Open"));
            assert_close(&format!("{golden}[{i}].High"), f(&c.ohlc.high), col("High"));
            assert_close(&format!("{golden}[{i}].Low"), f(&c.ohlc.low), col("Low"));
            assert_close(
                &format!("{golden}[{i}].Close"),
                f(&c.ohlc.close),
                col("Close"),
            );
            let volume = c.volume.as_ref().and_then(|v| v.as_decimal().to_f64());
            assert_close(&format!("{golden}[{i}].Volume"), volume, col("Volume"));
        }
    }
}

#[tokio::test]
async fn intraday_rejects_spans_longer_than_three_months() {
    let server = MockServer::start();
    mock_session(&server);
    let client = setup_client(&server);

    let err = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::M6)
        .interval(Interval::I5m)
        .fetch()
        .await
        .expect_err("6mo of intraday is over the limit");
    assert!(matches!(err, YfError::InvalidParams(_)), "{err:?}");

    let candles = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .range(Range::Max)
        .interval(Interval::W1)
        .auto_adjust(false)
        .fetch()
        .await
        .expect("weekly bars roll up the daily series");
    assert_eq!(candles.len(), 1);
}
