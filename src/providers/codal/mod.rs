//! Codal (`codal.ir`) filing search and embedded statement datasource.
//!
//! Matches `yfinance_ir.sources.codal`:
//!
//! * `GET search.codal.ir/api/search/v2/q` with `PascalCase` params answers
//!   `{"Total", "Page", "Letters"}`; `Page` is the page count.
//! * A letter `Url` is a relative `/Reports/Decision.aspx?LetterSerial=...` path; adding
//!   `SheetId=<n>` and fetching it on `www.codal.ir` returns HTML embedding
//!   `var datasource = {...};`.
//! * `SheetId` 0 = balance sheet, 1 = income statement, 9 = cash flow.

use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use url::Url;

use crate::core::{YfClient, YfError, fa_digits, get_json, get_text};

/// Codal category: financial statements.
pub const CATEGORY_FINANCIAL: i32 = 1;
/// Codal category: monthly activity reports.
pub const CATEGORY_MONTHLY: i32 = 3;
/// Letter type: interim / annual financial statements.
pub const LETTER_INTERIM_FS: i32 = 6;
/// Letter type: monthly activity report.
pub const LETTER_MONTHLY: i32 = 58;
/// `SheetId` of the balance sheet (صورت وضعیت مالی).
pub const SHEET_BALANCE: u32 = 0;
/// `SheetId` of the income statement (صورت سود و زیان).
pub const SHEET_INCOME: u32 = 1;
/// `SheetId` of the cash-flow statement (صورت جریان های نقدی).
pub const SHEET_CASHFLOW: u32 = 9;

const DEFAULT_MAX_PAGES: u32 = 20;

/// One Codal search hit (subset of fields used by the statement pipeline).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Letter {
    #[serde(rename = "Url")]
    pub url: Option<String>,
    #[serde(rename = "Title")]
    pub title: Option<String>,
    #[serde(rename = "PublishDateTime")]
    pub publish_date_time: Option<String>,
    #[serde(rename = "SentDateTime")]
    pub sent_date_time: Option<String>,
}

impl Letter {
    /// Sort key: ASCII-digit publish (or sent) timestamp, `YYYY/MM/DD HH:MM:SS`.
    #[must_use]
    pub fn publish_key(&self) -> String {
        fa_digits(
            self.publish_date_time
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(self.sent_date_time.as_deref())
                .unwrap_or(""),
        )
    }
}

#[derive(Debug, Deserialize)]
struct SearchPage {
    #[serde(rename = "Page")]
    page: Option<serde_json::Value>,
    #[serde(rename = "Letters")]
    letters: Option<Vec<Letter>>,
}

/// Letter search parameters (`yfinance_ir.sources.codal.letters`).
#[derive(Debug, Clone)]
pub struct LetterQuery<'a> {
    pub symbol: &'a str,
    pub category: i32,
    pub letter_type: i32,
    pub from_jdate: String,
    pub to_jdate: String,
}

fn page_count(value: Option<&serde_json::Value>) -> u32 {
    let parsed = match value {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    };
    parsed
        .and_then(|p| u32::try_from(p).ok())
        .filter(|p| *p > 0)
        .unwrap_or(1)
}

fn search_url(client: &YfClient, q: &LetterQuery<'_>, page: u32) -> Url {
    let mut url = client.codal_search().clone();
    url.query_pairs_mut()
        .append_pair("Symbol", q.symbol)
        .append_pair("Category", &q.category.to_string())
        .append_pair("PublisherType", "1")
        .append_pair("LetterType", &q.letter_type.to_string())
        .append_pair("Length", "-1")
        .append_pair("Audited", "true")
        .append_pair("NotAudited", "true")
        .append_pair("Mains", "true")
        .append_pair("Childs", "false")
        .append_pair("Consolidatable", "true")
        .append_pair("NotConsolidatable", "true")
        .append_pair("AuditorRef", "-1")
        .append_pair("CompanyState", "0")
        .append_pair("CompanyType", "-1")
        .append_pair("PageNumber", &page.to_string())
        .append_pair("TracingNo", "-1")
        .append_pair("Publisher", "false")
        .append_pair("IsNotAudited", "false")
        .append_pair("FromDate", &q.from_jdate)
        .append_pair("ToDate", &q.to_jdate);
    url
}

/// All matching letters, following `PageNumber` pagination (at most 20 pages).
///
/// # Errors
/// Propagates transport and JSON failures.
pub async fn letters(client: &YfClient, query: &LetterQuery<'_>) -> Result<Vec<Letter>, YfError> {
    let mut out = Vec::new();
    let mut page = 1;
    while page <= DEFAULT_MAX_PAGES {
        let url = search_url(client, query, page);
        let payload: SearchPage = get_json(client, &url).await?;
        let batch = payload.letters.unwrap_or_default();
        let total_pages = page_count(payload.page.as_ref());
        let empty = batch.is_empty();
        out.extend(batch);
        if page >= total_pages || empty {
            break;
        }
        page += 1;
    }
    Ok(out)
}

/// `datasource.sheets[].tables[].cells[]` of a Codal statement page.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Datasource {
    #[serde(default)]
    pub sheets: Option<Vec<Sheet>>,
}

/// One datasource sheet.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Sheet {
    #[serde(default)]
    pub tables: Option<Vec<Table>>,
}

/// One datasource table.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Table {
    #[serde(default)]
    pub cells: Option<Vec<Cell>>,
}

/// One datasource cell.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Cell {
    #[serde(rename = "rowSequence")]
    pub row_sequence: Option<i64>,
    #[serde(rename = "columnSequence")]
    pub column_sequence: Option<i64>,
    pub value: Option<serde_json::Value>,
    #[serde(rename = "periodEndToDate")]
    pub period_end_to_date: Option<String>,
}

fn datasource_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?sm)var\s+datasource\s*=\s*(\{.*?\})\s*;\s*$").expect("valid regex")
    })
}

/// Extract and parse the `var datasource = {...};` blob from a Codal page.
///
/// # Errors
/// Returns [`YfError::MissingData`] when the page embeds no datasource, or
/// [`YfError::Json`] when it cannot be parsed.
pub fn extract_datasource(html: &str, url: &str) -> Result<Datasource, YfError> {
    let caps = datasource_re()
        .captures(html)
        .ok_or_else(|| YfError::MissingData(format!("no embedded datasource at {url}")))?;
    let blob = caps.get(1).map_or("", |m| m.as_str());
    Ok(serde_json::from_str(blob)?)
}

/// Fetch a letter page (optionally a specific `SheetId`) and parse its datasource.
///
/// # Errors
/// Propagates transport failures and [`extract_datasource`] errors.
pub async fn datasource(
    client: &YfClient,
    letter_url: &str,
    sheet_id: Option<u32>,
) -> Result<Datasource, YfError> {
    let mut url = if letter_url.starts_with("http://") || letter_url.starts_with("https://") {
        Url::parse(letter_url)?
    } else {
        client.codal_base().join(letter_url)?
    };
    if let Some(sheet) = sheet_id {
        url.query_pairs_mut()
            .append_pair("SheetId", &sheet.to_string());
    }
    let html = get_text(client, &url).await?;
    extract_datasource(&html, url.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datasource_blob_is_extracted() {
        let html = "<html><script>\nvar datasource = {\"sheets\": [{\"tables\": []}]};\n</script>";
        let ds = extract_datasource(html, "x").unwrap();
        assert_eq!(ds.sheets.unwrap().len(), 1);
        assert!(matches!(
            extract_datasource("<html></html>", "x"),
            Err(YfError::MissingData(_))
        ));
    }

    #[test]
    fn publish_key_uses_ascii_digits() {
        let letter = Letter {
            publish_date_time: Some("۱۴۰۵/۰۵/۰۷ ۲۰:۱۷:۰۱".into()),
            ..Letter::default()
        };
        assert_eq!(letter.publish_key(), "1405/05/07 20:17:01");
    }

    #[test]
    fn page_count_defaults_to_one() {
        assert_eq!(page_count(None), 1);
        assert_eq!(page_count(Some(&serde_json::json!(3))), 3);
        assert_eq!(page_count(Some(&serde_json::json!("2"))), 2);
        assert_eq!(page_count(Some(&serde_json::json!(0))), 1);
    }
}
