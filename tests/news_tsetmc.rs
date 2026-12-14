//! Offline TSETMC news (Codal prepared + supervisor messages).

mod common;

use chrono::{TimeZone, Utc};
use common::{encode_segment, mock_tsetmc_json, setup_tsetmc_client};
use httpmock::MockServer;
use yfinance_ir_rs::Ticker;

const FOLAD_INS: &str = "46348559193224090";
const FOLAD_SYMBOL: &str = "فولاد";

fn mock_folad_news(server: &MockServer) {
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
    mock_tsetmc_json(
        server,
        &format!("/Codal/GetPreparedDataByInsCode/20/{FOLAD_INS}"),
        "tsetmc_codal_prepared_folad.json",
    );
    mock_tsetmc_json(
        server,
        &format!("/Msg/GetMsgByInsCode/{FOLAD_INS}"),
        "tsetmc_msg_folad.json",
    );
}

#[tokio::test]
async fn ticker_news_folad_from_fixtures() {
    let server = MockServer::start();
    mock_folad_news(&server);

    let client = setup_tsetmc_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);
    let articles = ticker.news().await.expect("news");

    assert!(
        articles.len() >= 6,
        "expected Codal rows + supervisor messages, got {}",
        articles.len()
    );

    let first_codal = articles
        .iter()
        .find(|a| a.uuid == "1590895")
        .expect("codal tracingNo uuid");
    assert!(first_codal.title.contains("گزارش فعالیت ماهانه"));
    assert_eq!(first_codal.publisher.as_deref(), Some("فولاد مبارکه اصفهان"));
    // publishDateTime_Gregorian = 2026-08-26T15:23:52 (naive wall time tagged Utc).
    assert_eq!(
        first_codal.published_at,
        Utc.with_ymd_and_hms(2026, 8, 26, 15, 23, 52).unwrap()
    );

    let supervisor = articles
        .iter()
        .find(|a| a.uuid == "1001")
        .expect("supervisor message");
    assert_eq!(supervisor.publisher.as_deref(), Some("TSETMC"));
    assert_eq!(supervisor.title, "پیام ناظر بازار فولاد");
    // dEven=20260820, hEven=103015 → 2026-08-20 10:30:15 tagged Utc.
    assert_eq!(
        supervisor.published_at,
        Utc.with_ymd_and_hms(2026, 8, 20, 10, 30, 15).unwrap()
    );
}
