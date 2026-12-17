//! Shared helpers for offline httpmock tests and gated live smoke tests.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use httpmock::Method::GET;
use httpmock::MockServer;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use url::Url;
use yfinance_ir_rs::{DisplayCurrency, RetryConfig, YfClient, YfClientBuilder};

pub const FOLAD_INS: &str = "46348559193224090";
pub const FOLAD_SYMBOL: &str = "فولاد";
pub const AHROM_INS: &str = "17914401175772326";
pub const AHROM_SYMBOL: &str = "اهرم";
pub const TEDPIX_INS: &str = "32097828799138957";
pub const TEDPIX_NAME: &str = "شاخص کل";
pub const CODAL_SEARCH_PATH: &str = "/api/search/v2/q";

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub fn load_fixture(name: &str) -> String {
    fs::read_to_string(fixture_path(name)).unwrap_or_else(|err| {
        panic!("failed to read fixture {name}: {err}");
    })
}

/// Golden output produced by `scripts/python_golden.py` from the Python reference.
pub fn load_golden(name: &str) -> serde_json::Value {
    serde_json::from_str(&load_fixture(&format!("golden/{name}.json")))
        .unwrap_or_else(|err| panic!("invalid golden {name}: {err}"))
}

fn builder(server: &MockServer) -> YfClientBuilder {
    let base = Url::parse(&server.base_url()).expect("mock base url");
    YfClientBuilder::default()
        .tsetmc_base(base.clone())
        .tsetmc_old_base(base.clone())
        .codal_search(base.join(CODAL_SEARCH_PATH).expect("codal search url"))
        .codal_base(base.clone())
        .sci_base(base.clone())
        .tgju_base(base.clone())
        .tgju_profile(base.join("profile/").expect("tgju profile"))
        .crypto_base(base)
        .min_interval(std::time::Duration::ZERO)
        .retry_config(RetryConfig {
            enabled: false,
            ..RetryConfig::default()
        })
}

/// Client with every provider base pointed at the mock server.
pub fn setup_client(server: &MockServer) -> YfClient {
    builder(server).build().expect("mock client")
}

/// Same as [`setup_client`] with an in-memory HTTP response cache.
pub fn setup_client_with_cache(server: &MockServer, ttl: std::time::Duration) -> YfClient {
    builder(server)
        .cache_ttl(ttl)
        .build()
        .expect("mock client with cache")
}

/// Same as [`setup_client`] with a display-currency preference.
pub fn setup_client_with_currency(server: &MockServer, currency: DisplayCurrency) -> YfClient {
    builder(server)
        .display_currency(currency)
        .build()
        .expect("mock client")
}

pub fn setup_tsetmc_client(server: &MockServer) -> YfClient {
    setup_client(server)
}

fn absolute(path: &str) -> String {
    if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    }
}

pub fn mock_tsetmc_json(server: &MockServer, path: &str, fixture: &str) {
    mock_json_body(server, path, &load_fixture(fixture));
}

pub fn mock_json_body(server: &MockServer, path: &str, body: &str) {
    let path = absolute(path);
    let body = body.to_owned();
    server.mock(|when, then| {
        when.method(GET).path(path);
        then.status(200)
            .header("content-type", "application/json")
            .body(body);
    });
}

pub fn mock_text(server: &MockServer, path: &str, content_type: &str, body: &str) {
    let path = absolute(path);
    let body = body.to_owned();
    let content_type = content_type.to_owned();
    server.mock(|when, then| {
        when.method(GET).path(path);
        then.status(200)
            .header("content-type", content_type)
            .body(body);
    });
}

pub fn search_path(query: &str) -> String {
    format!("/Instrument/GetInstrumentSearch/{}", encode_segment(query))
}

/// Every TSETMC route فولاد needs for history, info and market extras.
pub fn mock_folad(server: &MockServer) {
    mock_tsetmc_json(
        server,
        &search_path(FOLAD_SYMBOL),
        "tsetmc_search_folad.json",
    );
    for (path, fixture) in [
        (
            "Instrument/GetInstrumentIdentity",
            "tsetmc_identity_folad.json",
        ),
        ("Instrument/GetInstrumentInfo", "tsetmc_info_folad.json"),
        (
            "ClosingPrice/GetClosingPriceInfo",
            "tsetmc_closingprice_info_folad.json",
        ),
        (
            "ClosingPrice/GetPriceAdjustList",
            "tsetmc_adjust_folad.json",
        ),
        (
            "Instrument/GetInstrumentShareChange",
            "tsetmc_sharechange_folad.json",
        ),
        ("BestLimits", "tsetmc_bestlimits_folad.json"),
    ] {
        mock_tsetmc_json(server, &format!("/{path}/{FOLAD_INS}"), fixture);
    }
    mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetClosingPriceDailyList/{FOLAD_INS}/0"),
        "tsetmc_daily_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/ClientType/GetClientType/{FOLAD_INS}/1/0"),
        "tsetmc_clienttype_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Shareholder/{FOLAD_INS}/20260920"),
        "tsetmc_shareholders_folad.json",
    );
    let history = load_fixture("tsetmc_clienttype_history_folad.txt");
    server.mock(|when, then| {
        when.method(GET)
            .path("/tsev2/data/clienttype.aspx")
            .query_param("i", FOLAD_INS);
        then.status(200)
            .header("content-type", "text/plain")
            .body(history);
    });
}

/// اهرم (ETF): identity, NAV block and the option market watch. Info and quote reuse
/// the فولاد payloads, as in `scripts/python_golden.py`.
pub fn mock_ahrom(server: &MockServer) {
    mock_tsetmc_json(
        server,
        &search_path(AHROM_SYMBOL),
        "tsetmc_search_ahrom.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentIdentity/{AHROM_INS}"),
        "tsetmc_identity_ahrom.json",
    );
    mock_tsetmc_json(
        server,
        "/Instrument/GetInstrumentOptionMarketWatch/0",
        "tsetmc_option_watch.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Fund/GetETFByInsCode/{AHROM_INS}"),
        "tsetmc_etf_ahrom.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Instrument/GetInstrumentInfo/{AHROM_INS}"),
        "tsetmc_info_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/ClosingPrice/GetClosingPriceInfo/{AHROM_INS}"),
        "tsetmc_closingprice_info_folad.json",
    );
}

/// TEDPIX: no search hit, found in the flow-1 index list.
pub fn mock_tedpix(server: &MockServer) {
    mock_json_body(
        server,
        &search_path(TEDPIX_NAME),
        r#"{"instrumentSearch": []}"#,
    );
    mock_tsetmc_json(
        server,
        "/Index/GetIndexB1LastAll/All/1",
        "tsetmc_indices_flow1.json",
    );
    mock_json_body(
        server,
        "/Index/GetIndexB1LastAll/All/2",
        r#"{"indexB1": []}"#,
    );
    mock_tsetmc_json(
        server,
        &format!("/Index/GetIndexB2History/{TEDPIX_INS}"),
        "tsetmc_index_history_tedpix.json",
    );
}

/// Percent-encode a path segment the same way the library does.
pub fn encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*b));
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Compare an optional Rust number against a golden JSON number (or `null`) with a
/// relative tolerance for values the Python reference computes in binary floating point.
pub fn assert_close(field: &str, actual: Option<f64>, expected: &serde_json::Value) {
    match (actual, expected.as_f64()) {
        (None, None) => {}
        (Some(a), Some(e)) => {
            let tolerance = 1e-9 * e.abs().max(1.0);
            assert!((a - e).abs() <= tolerance, "{field}: rust={a} python={e}");
        }
        (a, _) => panic!("{field}: rust={a:?} python={expected}"),
    }
}

pub fn dec(value: Option<Decimal>) -> Option<f64> {
    value.and_then(|d| d.to_f64())
}

pub fn int(value: Option<u64>) -> Option<f64> {
    value.and_then(|v| Decimal::from(v).to_f64())
}

/// Whether live network smoke / fixture-recording tests should run.
///
/// Matches `yfinance-rs`: `YF_LIVE=1` (read-only sweep) or `YF_RECORD=1` (record path).
/// Ignored tests still early-return when neither is set, so `--ignored` alone is a no-op.
#[must_use]
pub fn live_or_record_enabled() -> bool {
    let live = std::env::var("YF_LIVE").ok().as_deref() == Some("1");
    let record = std::env::var("YF_RECORD").ok().as_deref() == Some("1");
    live || record
}

/// Whether the current process is recording fixtures (`YF_RECORD=1`).
#[must_use]
pub fn is_recording() -> bool {
    std::env::var("YF_RECORD").ok().as_deref() == Some("1")
}
