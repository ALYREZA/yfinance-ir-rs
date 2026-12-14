//! SCI CPI history and info from a synthetic `جدول 1` workbook, compared against the
//! Python reference's output on the same workbook (`scripts/python_golden.py`).

mod common;

use chrono::NaiveDate;
use common::{assert_close, dec, fixture_path, load_fixture, load_golden, setup_client};
use httpmock::Method::GET;
use httpmock::MockServer;
use rust_decimal::prelude::ToPrimitive;
use yfinance_ir_rs::{InstrumentKind, Interval, Range, Ticker, YfError, resolve};

const WORKBOOK_PATH: &str = "/Portals/0/Statistics/ts_national_140505-14050618165053.xlsx";

fn mock_sci(server: &MockServer) -> (httpmock::Mock<'_>, httpmock::Mock<'_>) {
    let page = server.mock(|when, then| {
        when.method(GET).path("/prices");
        then.status(200)
            .header("content-type", "text/html")
            .body(load_fixture("sci_prices.html"));
    });
    let bytes = std::fs::read(fixture_path("sci_ts_national.xlsx")).expect("workbook fixture");
    let workbook = server.mock(|when, then| {
        when.method(GET).path(WORKBOOK_PATH);
        then.status(200)
            .header(
                "content-type",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )
            .body(bytes);
    });
    (page, workbook)
}

#[tokio::test]
async fn cpi_resolves_offline() {
    let server = MockServer::start();
    let client = setup_client(&server);
    for alias in ["CPI", "cpi", "CPI_URBAN", "CPI_RURAL"] {
        let instrument = resolve(&client, alias).await.expect("sci alias");
        assert_eq!(instrument.kind, InstrumentKind::Macro, "{alias}");
    }
}

#[tokio::test]
async fn cpi_history_and_info_match_python() {
    let server = MockServer::start();
    let (page, workbook) = mock_sci(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, "CPI");

    let candles = ticker
        .history(Some(Range::Max), Some(Interval::M1), false)
        .await
        .expect("cpi history");
    let g = load_golden("cpi_history");
    let dates: Vec<NaiveDate> = g["index"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| NaiveDate::parse_from_str(&v.as_str().unwrap()[..10], "%Y-%m-%d").unwrap())
        .collect();
    assert_eq!(
        candles
            .iter()
            .map(|c| c.ts.date_naive())
            .collect::<Vec<_>>(),
        dates
    );
    for (i, c) in candles.iter().enumerate() {
        let close = c.ohlc.close.as_decimal().to_f64();
        assert_close("Close", close, &g["columns"]["Close"][i]);
        assert_eq!(c.ohlc.open, c.ohlc.close);
        assert!(c.volume.is_none(), "CPI has no volume");
        assert_eq!(c.currency.code(), "XXX");
    }

    let info = ticker.info().await.expect("cpi info");
    let g = load_golden("cpi_info");
    assert_eq!(info.quote_type, InstrumentKind::Macro);
    assert_eq!(info.long_name.as_deref(), g["longName"].as_str());
    assert_eq!(info.exchange.as_deref(), g["exchange"].as_str());
    assert!(info.currency.is_none());
    assert_eq!(info.frequency.as_deref(), g["frequency"].as_str());
    assert_eq!(info.base_year.map(i64::from), g["baseYear"].as_i64());
    assert_eq!(info.dataset.as_deref(), g["dataset"].as_str());
    assert_eq!(
        info.last_period.map(|d| d.to_string()).as_deref(),
        g["lastPeriod"].as_str()
    );
    for (key, value) in [
        ("regularMarketPrice", dec(info.regular_market_price)),
        ("previousClose", dec(info.previous_close)),
        ("monthlyInflation", dec(info.monthly_inflation)),
        ("annualInflation", dec(info.annual_inflation)),
    ] {
        assert_close(key, value, &g[key]);
    }

    // The workbook is cached for the client's SCI base: one scrape, one download.
    page.assert_calls(1);
    workbook.assert_calls(1);
}

#[tokio::test]
async fn cpi_rejects_intraday_and_unlinked_datasets() {
    let server = MockServer::start();
    mock_sci(&server);
    let client = setup_client(&server);

    let err = Ticker::new(&client, "CPI")
        .history(Some(Range::Max), Some(Interval::I1h), false)
        .await
        .expect_err("CPI is monthly");
    assert!(matches!(err, YfError::Unsupported(_)), "{err:?}");

    let err = Ticker::new(&client, "CPI_RURAL")
        .history(Some(Range::Max), None, false)
        .await
        .expect_err("ts_rural is not linked from the fixture page");
    assert!(err.to_string().contains("ts_rural"), "{err}");
}
