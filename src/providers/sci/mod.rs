//! Statistical Centre of Iran (`amar.org.ir`) consumer price index workbooks.
//!
//! Matches `yfinance_ir.sources.sci`: the `/prices` page links one
//! `/Portals/0/Statistics/ts_<key>_<stamp>.xlsx` workbook per series; sheet `جدول 1`
//! holds the index levels (row 1 title with the base year, row 2 Jalali years on the
//! first month of each year, row 3 month names, rows 4+ COICOP groups).
//!
//! `amar.org.ir` serves its certificate without the intermediate, so the page and the
//! workbook are fetched through the client's SCI HTTP client.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use chrono::NaiveDate;
use regex::Regex;
use url::Url;

use crate::core::{YfClient, YfError, get_bytes, get_text_with, jalali_to_gregorian};

/// Public alias → SCI workbook prefix.
pub const DATASETS: &[(&str, &str)] = &[
    ("CPI", "ts_national"),
    ("CPI_URBAN", "ts_urban"),
    ("CPI_RURAL", "ts_rural"),
];

/// Label of the headline index row in `جدول 1`.
pub const HEADLINE_ROW: &str = "شاخص کل";

/// Sheet holding index levels.
pub const INDEX_SHEET: &str = "جدول 1";

const PRICES_PATH: &str = "prices";

/// A downloaded workbook is trusted this long before the prices page is scraped again.
const MAX_CACHE_AGE: Duration = Duration::from_hours(24);

const MONTHS: [&str; 12] = [
    "فروردین",
    "اردیبهشت",
    "خرداد",
    "تیر",
    "مرداد",
    "شهریور",
    "مهر",
    "آبان",
    "آذر",
    "دی",
    "بهمن",
    "اسفند",
];

/// Workbook prefix for a public alias (`CPI`, `CPI_URBAN`, `CPI_RURAL`).
#[must_use]
pub fn dataset_prefix(alias: &str) -> Option<&'static str> {
    let upper = alias.trim().to_ascii_uppercase();
    DATASETS
        .iter()
        .find(|(a, _)| *a == upper)
        .map(|(_, prefix)| *prefix)
}

/// Parsed CPI series: monthly observations (oldest first) plus workbook metadata.
#[derive(Debug, Clone)]
pub struct SciSeries {
    /// `(first Gregorian day of the Jalali month, index level)`.
    pub observations: Vec<(NaiveDate, f64)>,
    /// Workbook title (normalized).
    pub title: String,
    /// Base year parsed from the title (`100=1400` → 1400).
    pub base_year: Option<i32>,
    /// Workbook prefix (`ts_national`, ...).
    pub dataset: String,
}

fn normalise(text: &str) -> String {
    text.replace('ي', "ی")
        .replace('ك', "ک")
        .replace(['\u{200c}', '\u{200f}'], "")
        .trim()
        .to_owned()
}

fn prices_url(client: &YfClient) -> Result<Url, YfError> {
    Ok(client.sci_base().join(PRICES_PATH)?)
}

/// Find the newest workbook link for `prefix` in the prices page HTML.
///
/// The trailing stamp is a Jalali publication timestamp, so the lexical max is newest.
pub fn newest_dataset_path(html: &str, prefix: &str) -> Option<String> {
    let pattern = format!(
        r#"(?i)"(/Portals/0/Statistics/({})[-_][^"]*\.xlsx)""#,
        regex::escape(prefix)
    );
    let re = Regex::new(&pattern).ok()?;
    re.captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned()))
        .max()
}

/// Newest `/Portals/0/Statistics/<prefix>...xlsx` URL linked from the prices page.
///
/// # Errors
/// Returns [`YfError::NotFound`] when the page links no workbook for `prefix`.
pub async fn dataset_url(client: &YfClient, prefix: &str) -> Result<Url, YfError> {
    let page = prices_url(client)?;
    let html = get_text_with(client, &page, true).await?;
    let path = newest_dataset_path(&html, prefix)
        .ok_or_else(|| YfError::NotFound(format!("no {prefix:?} workbook linked from {page}")))?;
    Ok(client.sci_base().join(&path)?)
}

type WorkbookCache = Mutex<HashMap<String, (Instant, Arc<Vec<u8>>)>>;

static WORKBOOKS: OnceLock<WorkbookCache> = OnceLock::new();

fn workbook_cache() -> &'static WorkbookCache {
    WORKBOOKS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Newest workbook bytes for `prefix`, downloaded at most once per day per SCI base.
///
/// # Errors
/// Propagates scrape and download failures.
pub async fn workbook(client: &YfClient, prefix: &str) -> Result<Arc<Vec<u8>>, YfError> {
    let key = format!("{}|{prefix}", client.sci_base());
    {
        let cache = workbook_cache().lock().expect("sci cache lock poisoned");
        if let Some((fetched, bytes)) = cache.get(&key)
            && fetched.elapsed() < MAX_CACHE_AGE
        {
            return Ok(Arc::clone(bytes));
        }
    }
    let url = dataset_url(client, prefix).await?;
    let bytes = Arc::new(get_bytes(client, &url, true).await?);
    workbook_cache()
        .lock()
        .expect("sci cache lock poisoned")
        .insert(key, (Instant::now(), Arc::clone(&bytes)));
    Ok(bytes)
}

fn cell_text(cell: Option<&Data>) -> String {
    match cell {
        Some(Data::String(s)) => s.clone(),
        Some(Data::Int(i)) => i.to_string(),
        Some(Data::Float(f)) if f.fract() == 0.0 && f.is_finite() => format!("{f:.0}"),
        Some(Data::Float(f)) => f.to_string(),
        _ => String::new(),
    }
}

fn cell_number(cell: Option<&Data>) -> Option<f64> {
    match cell? {
        #[allow(
            clippy::cast_precision_loss,
            reason = "index levels are far below 2^52"
        )]
        Data::Int(i) => Some(*i as f64),
        Data::Float(f) if f.is_finite() => Some(*f),
        Data::String(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    }
}

fn base_year(title: &str) -> Option<i32> {
    let re = Regex::new(r"100\s*=\s*(\d{4})|(\d{4})\s*=\s*100").ok()?;
    let caps = re.captures(title)?;
    caps.get(1)
        .or_else(|| caps.get(2))
        .and_then(|m| m.as_str().parse().ok())
}

/// Parse one COICOP row of an SCI workbook (`row_label` defaults to [`HEADLINE_ROW`]).
///
/// # Errors
/// Returns [`YfError::InvalidData`] for unreadable workbooks and
/// [`YfError::MissingData`] when the sheet or row is absent.
pub fn parse_workbook(bytes: &[u8], row_label: &str, dataset: &str) -> Result<SciSeries, YfError> {
    let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|err| YfError::InvalidData(format!("unreadable SCI workbook: {err}")))?;
    if !book.sheet_names().iter().any(|name| name == INDEX_SHEET) {
        return Err(YfError::MissingData(format!(
            "SCI workbook has no {INDEX_SHEET:?} sheet"
        )));
    }
    let range = book
        .worksheet_range(INDEX_SHEET)
        .map_err(|err| YfError::InvalidData(format!("unreadable {INDEX_SHEET:?}: {err}")))?;
    let Some((last_row, last_col)) = range.end() else {
        return Err(YfError::MissingData("SCI workbook has no data rows".into()));
    };
    if last_row < 3 {
        return Err(YfError::MissingData("SCI workbook has no data rows".into()));
    }
    let at = |row: u32, col: u32| range.get_value((row, col));

    let title = normalise(&cell_text(at(0, 0)));
    let wanted = normalise(row_label);
    let target_row = (3..=last_row)
        .find(|row| normalise(&cell_text(at(*row, 0))) == wanted)
        .ok_or_else(|| YfError::MissingData(format!("SCI workbook has no {row_label:?} row")))?;

    let mut observations = Vec::new();
    let mut year: Option<i32> = None;
    for col in 1..=last_col {
        let year_text = cell_text(at(1, col));
        if !year_text.is_empty() {
            year = year_text.trim().parse().ok();
        }
        let month_name = normalise(&cell_text(at(2, col)));
        let month = MONTHS
            .iter()
            .position(|m| *m == month_name)
            .and_then(|i| u32::try_from(i + 1).ok());
        let (Some(y), Some(m)) = (year, month) else {
            continue;
        };
        let Some(value) = cell_number(at(target_row, col)) else {
            continue;
        };
        observations.push((jalali_to_gregorian(y, m, 1)?, value));
    }
    observations.sort_by_key(|(d, _)| *d);

    Ok(SciSeries {
        observations,
        base_year: base_year(&title),
        title,
        dataset: dataset.to_owned(),
    })
}

/// Headline series for a public alias.
///
/// # Errors
/// Returns [`YfError::NotFound`] for unknown aliases, or scrape/parse failures.
pub async fn series(client: &YfClient, alias: &str) -> Result<SciSeries, YfError> {
    let prefix = dataset_prefix(alias)
        .ok_or_else(|| YfError::NotFound(format!("unknown SCI series: {alias:?}")))?;
    let bytes = workbook(client, prefix).await?;
    parse_workbook(&bytes, HEADLINE_ROW, prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRICES_HTML: &str = r#"
<a href="/Portals/0/Statistics/ts_national_140401-14040101090000.xlsx">old</a>
<a href="/Portals/0/Statistics/ts_national_140505-14050618165053.xlsx">new</a>
<a href="/Portals/0/Statistics/ts_urban_140505-14050618165804.xlsx">urban</a>
"#;

    #[test]
    fn newest_link_wins() {
        let path = newest_dataset_path(PRICES_HTML, "ts_national").unwrap();
        assert!(path.ends_with("ts_national_140505-14050618165053.xlsx"));
        assert!(newest_dataset_path(PRICES_HTML, "ts_rural").is_none());
    }

    #[test]
    fn base_year_both_orders() {
        assert_eq!(base_year("برمبنای سال پایه 100=1400"), Some(1400));
        assert_eq!(base_year("1395 = 100"), Some(1395));
        assert_eq!(base_year("no year"), None);
    }

    #[test]
    fn normalise_unifies_kaf() {
        assert_eq!(normalise(" شاخص كل "), HEADLINE_ROW);
    }
}
