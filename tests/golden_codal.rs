//! Codal datasource parsing compared against golden outputs of the Python reference
//! (`yfinance_ir.fundamentals.parse_datasource`, commit 6e9f039).

mod common;

use common::load_fixture;
use rust_decimal::Decimal;
use serde::Deserialize;
use yfinance_ir_rs::StatementTable;

#[derive(Deserialize)]
struct Golden {
    periods: Vec<String>,
    rows: Vec<(String, Vec<Option<f64>>)>,
}

fn assert_matches_golden(fixture: &str) {
    let table = StatementTable::from_datasource_json(&load_fixture(&format!("{fixture}.json")))
        .expect("parse datasource");
    let golden: Golden =
        serde_json::from_str(&load_fixture(&format!("golden/{fixture}.json"))).expect("golden");

    let periods: Vec<String> = table.periods.iter().map(ToString::to_string).collect();
    assert_eq!(periods, golden.periods, "{fixture}: periods");

    let labels: Vec<&str> = table.rows.iter().map(|(l, _)| l.as_str()).collect();
    let golden_labels: Vec<&str> = golden.rows.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, golden_labels, "{fixture}: row labels");

    for ((label, values), (_, expected)) in table.rows.iter().zip(&golden.rows) {
        let expected: Vec<Option<Decimal>> = expected
            .iter()
            .map(|v| v.map(|f| Decimal::try_from(f).expect("finite golden value")))
            .collect();
        assert_eq!(values, &expected, "{fixture}: values of {label}");
    }
}

#[test]
fn income_statement_matches_python_golden() {
    assert_matches_golden("codal_income_folad");
}

#[test]
fn cashflow_statement_matches_python_golden() {
    assert_matches_golden("codal_cashflow_folad");
}
