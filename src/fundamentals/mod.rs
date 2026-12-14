//! Codal financial statements as wide tables (line item × period end).
//!
//! Ports `yfinance_ir.fundamentals`: the largest table of a filing's embedded
//! `datasource` is read cell by cell; the label column holds Persian line items and
//! the period columns carry a Jalali `periodEndToDate`. Percentage-change columns have
//! no period and are dropped. For a period that appears twice (restated vs. original),
//! the column with more non-zero cells wins. Several filings are merged newest first,
//! so the latest filing supplies each period.

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use chrono::{Datelike, NaiveDate, Utc};
use paft::money::Currency;
use rust_decimal::Decimal;

use crate::core::prefs::DisplayCurrency;
use crate::core::{YfClient, YfError, fa_digits, gregorian_to_jalali, jalali_to_gregorian};
use crate::providers::codal::{self, Datasource, Letter, LetterQuery};
use crate::resolve::normalize_with;

/// Annual / interim filings merged per statement (Python `max_letters=8`).
const STATEMENT_MAX_LETTERS: usize = 8;
/// Monthly activity reports merged (Python `max_letters=12`).
const MONTHLY_MAX_LETTERS: usize = 12;

/// A wide financial table: one row per line item, one column per period end.
///
/// Periods are Gregorian period-end dates, newest first. A cell is `None` when the
/// filing has no number for that line item and period.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatementTable {
    /// Period-end dates (Gregorian), newest first.
    pub periods: Vec<NaiveDate>,
    /// `(line item label, value per period)`; values align with [`Self::periods`].
    pub rows: Vec<(String, Vec<Option<Decimal>>)>,
    /// Currency of monetary cells (`IRR` / `IRT`), or `None` when the table mixes
    /// units (monthly activity reports carry physical quantities alongside amounts).
    ///
    /// Codal statements are usually filed in millions; the scale is unchanged.
    pub currency: Option<Currency>,
}

impl StatementTable {
    /// Whether the table has no rows or no periods.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty() || self.periods.is_empty()
    }

    /// Values of the first row whose label equals `label` after normalization.
    #[must_use]
    pub fn row(&self, label: &str) -> Option<&[Option<Decimal>]> {
        let wanted = normalize_with(label, false);
        self.rows
            .iter()
            .find(|(l, _)| *l == wanted)
            .map(|(_, v)| v.as_slice())
    }

    /// Value of `label` at `period`.
    #[must_use]
    pub fn value(&self, label: &str, period: NaiveDate) -> Option<Decimal> {
        let col = self.periods.iter().position(|p| *p == period)?;
        self.row(label)?.get(col).copied().flatten()
    }

    /// Parse a raw Codal `datasource` JSON document (one filing, unscaled Rial values).
    ///
    /// # Errors
    /// Returns [`YfError::Json`] when the document is not a datasource object.
    pub fn from_datasource_json(json: &str) -> Result<Self, YfError> {
        let ds: Datasource = serde_json::from_str(json)?;
        Ok(parse_datasource(&ds))
    }

    fn scaled(mut self, display: DisplayCurrency) -> Result<Self, YfError> {
        if display == DisplayCurrency::Irt {
            for (_, values) in &mut self.rows {
                for v in values.iter_mut().flatten() {
                    *v /= Decimal::TEN;
                }
            }
        }
        self.currency = Some(display.to_currency()?);
        Ok(self)
    }
}

/// Which Codal statement to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Statement {
    Income,
    Balance,
    Cashflow,
}

impl Statement {
    const fn sheet_id(self) -> u32 {
        match self {
            Self::Income => codal::SHEET_INCOME,
            Self::Balance => codal::SHEET_BALANCE,
            Self::Cashflow => codal::SHEET_CASHFLOW,
        }
    }
}

fn jalali_period(text: Option<&str>) -> Option<NaiveDate> {
    let text = fa_digits(text?);
    let mut parts = text.trim().split('/');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || y.len() != 4
        || !(1..=2).contains(&m.len())
        || !(1..=2).contains(&d.len())
        || ![y, m, d]
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    jalali_to_gregorian(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?).ok()
}

fn value_text(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// Codal number: Persian digits, comma grouping, `(1,234)` negatives, `-`/`--` = missing.
fn number(text: &str) -> Option<Decimal> {
    let cleaned = fa_digits(text).trim().replace(',', "");
    if cleaned.is_empty() || cleaned == "-" || cleaned == "--" {
        return None;
    }
    let (negative, body) = cleaned
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .map_or((false, cleaned.as_str()), |inner| (true, inner));
    let parsed = Decimal::from_str(body)
        .or_else(|_| Decimal::from_scientific(body))
        .ok()?;
    Some(if negative { -parsed } else { parsed })
}

fn pick_cells(ds: &Datasource) -> &[codal::Cell] {
    let mut best: &[codal::Cell] = &[];
    for sheet in ds.sheets.as_deref().unwrap_or_default() {
        for table in sheet.tables.as_deref().unwrap_or_default() {
            let cells = table.cells.as_deref().unwrap_or_default();
            if cells.len() > best.len() {
                best = cells;
            }
        }
    }
    best
}

/// One filing → table (unscaled, no currency tag).
fn parse_datasource(ds: &Datasource) -> StatementTable {
    let cells = pick_cells(ds);
    if cells.is_empty() {
        return StatementTable::default();
    }
    let label_column = cells
        .iter()
        .map(|c| c.column_sequence.filter(|v| *v != 0).unwrap_or(1))
        .min()
        .unwrap_or(1);

    // Insertion-ordered maps mirror the Python dicts.
    let mut labels: Vec<(i64, String)> = Vec::new();
    let mut periods: Vec<(i64, NaiveDate)> = Vec::new();
    let mut values: HashMap<(i64, i64), Decimal> = HashMap::new();

    for cell in cells {
        let (Some(row), Some(column)) = (cell.row_sequence, cell.column_sequence) else {
            continue;
        };
        if let Some(period) = jalali_period(cell.period_end_to_date.as_deref())
            && !periods.iter().any(|(c, _)| *c == column)
        {
            periods.push((column, period));
        }
        let text = value_text(cell.value.as_ref());
        if column == label_column {
            let label = normalize_with(text.as_deref().unwrap_or(""), false);
            if !label.is_empty() && number(&label).is_none() {
                if let Some(slot) = labels.iter_mut().find(|(r, _)| *r == row) {
                    slot.1 = label;
                } else {
                    labels.push((row, label));
                }
            }
            continue;
        }
        if let Some(n) = text.as_deref().and_then(number) {
            values.insert((row, column), n);
        }
    }

    if labels.is_empty() || periods.is_empty() {
        return StatementTable::default();
    }

    let filled = |column: i64| {
        values
            .iter()
            .filter(|((_, c), v)| *c == column && !v.is_zero())
            .count()
    };
    let mut by_period: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    for (column, period) in &periods {
        match by_period.get(period) {
            Some(current) if filled(*column) <= filled(*current) => {}
            _ => {
                by_period.insert(*period, *column);
            }
        }
    }

    // A label repeated on several rows takes the last row's values (dict overwrite) but
    // keeps the position of its first row.
    let mut source_row: HashMap<&str, i64> = HashMap::new();
    for (row, label) in &labels {
        source_row.insert(label.as_str(), *row);
    }
    let mut ordered: Vec<&(i64, String)> = labels.iter().collect();
    ordered.sort_by_key(|(row, _)| *row);

    let period_cols: Vec<(NaiveDate, i64)> = by_period.into_iter().rev().collect();
    let mut rows = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for (_, label) in ordered {
        if seen.contains(&label.as_str()) {
            continue;
        }
        seen.push(label.as_str());
        let row = source_row[label.as_str()];
        let cells: Vec<Option<Decimal>> = period_cols
            .iter()
            .map(|(_, col)| values.get(&(row, *col)).copied())
            .collect();
        if cells.iter().all(Option::is_none) {
            continue;
        }
        rows.push((label.clone(), cells));
    }

    StatementTable {
        periods: period_cols.into_iter().map(|(p, _)| p).collect(),
        rows,
        currency: None,
    }
}

/// Merge filings newest first: each period comes from the latest filing reporting it.
fn merge(tables: Vec<StatementTable>) -> StatementTable {
    let mut order: Vec<String> = Vec::new();
    let mut columns: BTreeMap<NaiveDate, HashMap<String, Option<Decimal>>> = BTreeMap::new();
    for table in tables {
        for (label, _) in &table.rows {
            if !order.contains(label) {
                order.push(label.clone());
            }
        }
        for (idx, period) in table.periods.iter().enumerate() {
            columns.entry(*period).or_insert_with(|| {
                table
                    .rows
                    .iter()
                    .map(|(label, vals)| (label.clone(), vals.get(idx).copied().flatten()))
                    .collect()
            });
        }
    }
    let periods: Vec<NaiveDate> = columns.keys().rev().copied().collect();
    let rows = order
        .into_iter()
        .map(|label| {
            let vals = periods
                .iter()
                .map(|p| columns[p].get(&label).copied().flatten())
                .collect();
            (label, vals)
        })
        .collect();
    StatementTable {
        periods,
        rows,
        currency: None,
    }
}

async fn collect(
    client: &YfClient,
    mut letters: Vec<Letter>,
    sheet_id: Option<u32>,
    max_letters: usize,
) -> Result<StatementTable, YfError> {
    letters.sort_by_key(|l| std::cmp::Reverse(l.publish_key()));
    letters.truncate(max_letters);

    let mut tables = Vec::new();
    let mut first_error = None;
    for letter in letters {
        let Some(url) = letter.url.as_deref().filter(|u| !u.is_empty()) else {
            continue;
        };
        match codal::datasource(client, url, sheet_id).await {
            Ok(ds) => {
                let table = parse_datasource(&ds);
                if !table.is_empty() {
                    tables.push(table);
                }
            }
            Err(err) => {
                first_error.get_or_insert(err);
            }
        }
    }
    if tables.is_empty()
        && let Some(err) = first_error
    {
        return Err(err);
    }
    Ok(merge(tables))
}

fn default_window(years: i32) -> (String, String) {
    let today = Utc::now()
        .with_timezone(&chrono_tz::Asia::Tehran)
        .date_naive();
    let (jy, _, _) = gregorian_to_jalali(today.year(), today.month(), today.day());
    (format!("{:04}/01/01", jy - years), format!("{jy:04}/12/29"))
}

fn is_annual(letter: &Letter) -> bool {
    let title = fa_digits(letter.title.as_deref().unwrap_or(""));
    title.contains("سال مالی") || title.contains("12 ماهه")
}

/// Annual (or with `quarterly`, all interim) statements for a Codal symbol.
pub(crate) async fn statements(
    client: &YfClient,
    symbol: &str,
    statement: Statement,
    quarterly: bool,
    display: DisplayCurrency,
) -> Result<StatementTable, YfError> {
    let (from_jdate, to_jdate) = default_window(5);
    let query = LetterQuery {
        symbol,
        category: codal::CATEGORY_FINANCIAL,
        letter_type: codal::LETTER_INTERIM_FS,
        from_jdate,
        to_jdate,
    };
    let letters = codal::letters(client, &query).await?;
    if letters.is_empty() {
        return Err(YfError::NotFound(format!(
            "no Codal filings for {symbol:?}"
        )));
    }
    let selected = if quarterly {
        letters
    } else {
        let annual: Vec<Letter> = letters.iter().filter(|l| is_annual(l)).cloned().collect();
        if annual.is_empty() { letters } else { annual }
    };
    collect(
        client,
        selected,
        Some(statement.sheet_id()),
        STATEMENT_MAX_LETTERS,
    )
    .await?
    .scaled(display)
}

/// Monthly activity reports (production / sales), unscaled and untagged.
pub(crate) async fn monthly_activity(
    client: &YfClient,
    symbol: &str,
) -> Result<StatementTable, YfError> {
    let (from_jdate, to_jdate) = default_window(2);
    let query = LetterQuery {
        symbol,
        category: codal::CATEGORY_MONTHLY,
        letter_type: codal::LETTER_MONTHLY,
        from_jdate,
        to_jdate,
    };
    let letters = codal::letters(client, &query).await?;
    if letters.is_empty() {
        return Err(YfError::NotFound(format!(
            "no monthly filings for {symbol:?}"
        )));
    }
    collect(client, letters, None, MONTHLY_MAX_LETTERS).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cell(row: i64, col: i64, value: &str, period: &str) -> serde_json::Value {
        json!({
            "rowSequence": row,
            "columnSequence": col,
            "value": value,
            "periodEndToDate": period,
        })
    }

    fn table(cells: &[serde_json::Value]) -> StatementTable {
        let doc = json!({"sheets": [{"tables": [{"cells": cells}]}]});
        StatementTable::from_datasource_json(&doc.to_string()).unwrap()
    }

    #[test]
    fn numbers_accept_codal_forms() {
        assert_eq!(number("1,234"), Some(Decimal::from(1234)));
        assert_eq!(number("(1,234)"), Some(Decimal::from(-1234)));
        assert_eq!(number("۱۲۳"), Some(Decimal::from(123)));
        assert_eq!(number("-"), None);
        assert_eq!(number("--"), None);
        assert_eq!(number("درآمد"), None);
    }

    #[test]
    fn percentage_columns_without_period_are_dropped() {
        let t = table(&[
            cell(1, 1, "شرح", ""),
            cell(1, 2, "1403/12/30", "1403/12/30"),
            cell(1, 3, "درصد تغییر", ""),
            cell(2, 1, "درآمد عملیاتی", ""),
            cell(2, 2, "1000", ""),
            cell(2, 3, "25", ""),
        ]);
        assert_eq!(
            t.periods,
            vec![NaiveDate::from_ymd_opt(2025, 3, 20).unwrap()]
        );
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0].1, vec![Some(Decimal::from(1000))]);
    }

    #[test]
    fn richer_duplicate_period_column_wins() {
        let t = table(&[
            cell(1, 1, "شرح", ""),
            cell(1, 2, "", "1403/12/30"),
            cell(1, 3, "", "1403/12/30"),
            cell(2, 1, "فروش", ""),
            cell(2, 2, "0", ""),
            cell(2, 3, "500", ""),
        ]);
        assert_eq!(t.rows[0].1, vec![Some(Decimal::from(500))]);
    }

    #[test]
    fn section_headers_without_numbers_are_dropped_and_periods_sorted() {
        let t = table(&[
            cell(1, 1, "شرح", ""),
            cell(1, 2, "", "1402/12/29"),
            cell(1, 3, "", "1403/12/30"),
            cell(2, 1, "عملیات در حال تداوم:", ""),
            cell(3, 1, "فروش", ""),
            cell(3, 2, "10", ""),
            cell(3, 3, "20", ""),
        ]);
        assert_eq!(t.rows.len(), 1);
        assert!(t.periods[0] > t.periods[1]);
        assert_eq!(
            t.rows[0].1,
            vec![Some(Decimal::from(20)), Some(Decimal::from(10))]
        );
    }

    #[test]
    fn merge_prefers_newest_filing_per_period() {
        let p1 = NaiveDate::from_ymd_opt(2025, 3, 20).unwrap();
        let p0 = NaiveDate::from_ymd_opt(2024, 3, 19).unwrap();
        let newest = StatementTable {
            periods: vec![p1, p0],
            rows: vec![(
                "فروش".into(),
                vec![Some(Decimal::from(20)), Some(Decimal::from(11))],
            )],
            currency: None,
        };
        let older = StatementTable {
            periods: vec![p0],
            rows: vec![
                ("فروش".into(), vec![Some(Decimal::from(10))]),
                ("سود".into(), vec![Some(Decimal::from(3))]),
            ],
            currency: None,
        };
        let merged = merge(vec![newest, older]);
        assert_eq!(merged.periods, vec![p1, p0]);
        assert_eq!(merged.value("فروش", p0), Some(Decimal::from(11)));
        assert_eq!(merged.value("سود", p0), None);
    }

    #[test]
    fn irt_scaling_divides_by_ten() {
        let t = StatementTable {
            periods: vec![NaiveDate::from_ymd_opt(2025, 3, 20).unwrap()],
            rows: vec![("فروش".into(), vec![Some(Decimal::from(1000)), None])],
            currency: None,
        }
        .scaled(DisplayCurrency::Irt)
        .unwrap();
        assert_eq!(t.rows[0].1[0], Some(Decimal::from(100)));
        assert_eq!(t.currency.unwrap().code(), "IRT");
    }
}
