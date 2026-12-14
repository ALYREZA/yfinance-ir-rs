//! Codal statements end to end: letter search → statement pages (`SheetId`) → merged table.

mod common;

use common::{CODAL_SEARCH_PATH, FOLAD_SYMBOL, load_fixture, mock_folad, setup_client};
use httpmock::Method::GET;
use httpmock::MockServer;
use rust_decimal::Decimal;
use yfinance_ir_rs::{Currency, StatementTable, Ticker, YfError};

fn page(datasource: &str) -> String {
    format!("<html><body><script>\nvar datasource = {datasource};\n</script></body></html>")
}

fn mock_codal(server: &MockServer) {
    let letters = load_fixture("codal_letters_folad.json");
    server.mock(|when, then| {
        when.method(GET)
            .path(CODAL_SEARCH_PATH)
            .query_param("Symbol", FOLAD_SYMBOL)
            .query_param("Category", "1")
            .query_param("LetterType", "6");
        then.status(200)
            .header("content-type", "application/json")
            .body(letters);
    });
    for (sheet, fixture) in [
        ("1", "codal_income_folad.json"),
        ("9", "codal_cashflow_folad.json"),
    ] {
        let body = page(&load_fixture(fixture));
        server.mock(|when, then| {
            when.method(GET)
                .path("/Reports/Decision.aspx")
                .query_param("SheetId", sheet);
            then.status(200)
                .header("content-type", "text/html; charset=utf-8")
                .body(body);
        });
    }

    let monthly_letters = r#"{"Total": 1, "Page": 1, "Letters": [
        {"Url": "/Reports/Decision.aspx?LetterSerial=monthly&rt=0&let=58",
         "Title": "گزارش فعالیت ماهانه دوره ۱ ماهه منتهی به ۱۴۰۵/۰۶/۳۱",
         "PublishDateTime": "۱۴۰۵/۰۷/۱۰ ۱۰:۰۰:۰۰", "SentDateTime": "۱۴۰۵/۰۷/۱۰ ۱۰:۰۰:۰۰"}]}"#;
    server.mock(|when, then| {
        when.method(GET)
            .path(CODAL_SEARCH_PATH)
            .query_param("Category", "3")
            .query_param("LetterType", "58");
        then.status(200)
            .header("content-type", "application/json")
            .body(monthly_letters);
    });
    let monthly = page(
        r#"{"sheets":[{"tables":[{"cells":[
        {"rowSequence":1,"columnSequence":1,"value":"شرح","periodEndToDate":""},
        {"rowSequence":1,"columnSequence":2,"value":"1405/06/31","periodEndToDate":"1405/06/31"},
        {"rowSequence":2,"columnSequence":1,"value":"تولید (تن)","periodEndToDate":""},
        {"rowSequence":2,"columnSequence":2,"value":"۱,۲۰۰","periodEndToDate":""}]}]}]}"#,
    );
    server.mock(|when, then| {
        when.method(GET)
            .path("/Reports/Decision.aspx")
            .query_param("LetterSerial", "monthly")
            .query_param_missing("SheetId");
        then.status(200)
            .header("content-type", "text/html; charset=utf-8")
            .body(monthly);
    });
}

fn operating_cash_lines(table: &StatementTable) -> Vec<&str> {
    table
        .rows
        .iter()
        .map(|(label, _)| label.as_str())
        .filter(|l| l.contains("نقد") && l.contains("عملیاتی"))
        .collect()
}

#[tokio::test]
async fn statements_read_the_requested_sheet() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_codal(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);

    let income = ticker.income_stmt(None).await.expect("income statement");
    let expected =
        StatementTable::from_datasource_json(&load_fixture("codal_income_folad.json")).unwrap();
    assert_eq!(income.periods, expected.periods);
    assert_eq!(income.rows, expected.rows);
    assert_eq!(income.currency.as_ref().map(Currency::code), Some("IRR"));
    assert_eq!(operating_cash_lines(&income), Vec::<&str>::new());

    let cashflow = ticker.cashflow(None).await.expect("cash flow");
    assert_ne!(operating_cash_lines(&cashflow), Vec::<&str>::new());
    let quarterly = ticker
        .quarterly_cashflow(None)
        .await
        .expect("quarterly cash flow");
    assert_ne!(operating_cash_lines(&quarterly), Vec::<&str>::new());

    let toman = ticker
        .income_stmt(Some(Currency::other("IRT").unwrap()))
        .await
        .expect("income statement in IRT");
    assert_eq!(toman.currency.as_ref().map(Currency::code), Some("IRT"));
    let (label, rial_values) = &income.rows[0];
    let toman_values = toman.row(label).expect("same rows");
    for (rial, toman) in rial_values.iter().zip(toman_values) {
        assert_eq!(rial.map(|v| v / Decimal::TEN), *toman);
    }
}

#[tokio::test]
async fn a_sheet_no_filing_serves_is_an_error() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_codal(&server);
    let client = setup_client(&server);

    let err = Ticker::new(&client, FOLAD_SYMBOL)
        .balance_sheet(None)
        .await
        .expect_err("no balance-sheet page is mocked");
    assert!(!matches!(err, YfError::Unsupported(_)), "{err:?}");
}

#[tokio::test]
async fn monthly_activity_is_unscaled_and_untagged() {
    let server = MockServer::start();
    mock_folad(&server);
    mock_codal(&server);
    let client = setup_client(&server);

    let table = Ticker::new(&client, FOLAD_SYMBOL)
        .monthly_activity()
        .await
        .expect("monthly activity");
    assert!(table.currency.is_none());
    assert_eq!(table.periods.len(), 1);
    assert_eq!(table.periods[0].to_string(), "2026-09-22");
    assert_eq!(
        table.value("تولید (تن)", table.periods[0]),
        Some(Decimal::from(1200))
    );
}

#[tokio::test]
async fn statements_need_a_company() {
    let server = MockServer::start();
    let client = setup_client(&server);

    let err = Ticker::new(&client, "CPI")
        .income_stmt(None)
        .await
        .expect_err("CPI has no statements");
    assert!(matches!(err, YfError::Unsupported(_)), "{err:?}");
}

#[tokio::test]
async fn no_filings_is_not_found() {
    let server = MockServer::start();
    mock_folad(&server);
    server.mock(|when, then| {
        when.method(GET).path(CODAL_SEARCH_PATH);
        then.status(200)
            .header("content-type", "application/json")
            .body(r#"{"Total": 0, "Page": 1, "Letters": []}"#);
    });
    let client = setup_client(&server);

    let err = Ticker::new(&client, FOLAD_SYMBOL)
        .income_stmt(None)
        .await
        .expect_err("no filings");
    assert!(matches!(err, YfError::NotFound(_)), "{err:?}");
    assert!(err.to_string().contains("no Codal filings"), "{err}");
}
