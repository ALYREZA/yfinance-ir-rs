//! TGJU (`api.tgju.org`) FX / gold / coin daily series.
//!
//! Ports `yfinance_ir.sources.tgju`. Primary feed is
//! `GET /v1/market/indicator/summary-table-data/{slug}` (Rial OHLC, Gregorian
//! `YYYY/MM/DD` in column 6). When that answer is empty, the profile page
//! `chartData` scrape is used as a close-only fallback.

use crate::core::{YfClient, YfError, get_json, get_text};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

/// Human ticker → TGJU slug (Python `ALIASES`).
pub const ALIASES: &[(&str, &str)] = &[
    ("USD", "price_dollar_rl"),
    ("EUR", "price_eur"),
    ("AED", "price_aed"),
    ("GBP", "price_gbp"),
    ("TRY", "price_try"),
    ("CNY", "price_cny"),
    ("CAD", "price_cad"),
    ("AUD", "price_aud"),
    ("GOLD18", "geram18"),
    ("GOLD24", "geram24"),
    ("MESGHAL", "mesghal"),
    ("ONS", "ons"),
    ("COIN", "sekee"),
    ("COIN_HALF", "nim"),
    ("COIN_QUARTER", "rob"),
    ("COIN_GRAM", "gerami"),
];

/// One daily TGJU bar (Rial prices), oldest-first callers sort after fetch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TgjuBar {
    /// Session date (Gregorian).
    pub day: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}

/// Map a user query to a TGJU slug (`USD` → `price_dollar_rl`, raw slug passthrough).
#[must_use]
pub fn slug_for(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some((_, slug)) = ALIASES.iter().find(|(alias, _)| *alias == upper) {
        return Some((*slug).to_owned());
    }
    if trimmed
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Some(trimmed.to_owned());
    }
    None
}

#[derive(Debug, Deserialize)]
struct SummaryEnvelope {
    data: Option<Vec<Value>>,
}

/// Daily OHLC for `slug`, oldest first. Falls back to the profile chart when empty.
///
/// # Errors
/// Transport / parse failures, or neither feed yields bars.
pub async fn history(client: &YfClient, slug: &str) -> Result<Vec<TgjuBar>, YfError> {
    let mut url = client
        .tgju_base()
        .join(&format!("indicator/summary-table-data/{slug}"))?;
    url.query_pairs_mut()
        .append_pair("lang", "fa")
        .append_pair("order_dir", "asc")
        .append_pair("draw", "1")
        .append_pair("start", "0")
        .append_pair("length", "100000");

    let rows = match get_json::<SummaryEnvelope>(client, &url).await {
        Ok(payload) => payload.data.unwrap_or_default(),
        Err(
            YfError::MissingData(_)
            | YfError::NotFound(_)
            | YfError::Json(_)
            | YfError::InvalidData(_)
            | YfError::ServerError { .. }
            | YfError::Status { .. },
        ) => Vec::new(),
        Err(err) => return Err(err),
    };

    let mut out = Vec::new();
    for row in rows {
        let Some(cells) = row.as_array() else {
            continue;
        };
        if cells.len() < 7 {
            continue;
        }
        let open = parse_number(&cells[0]);
        let low = parse_number(&cells[1]);
        let high = parse_number(&cells[2]);
        let close = parse_number(&cells[3]);
        let Some(day) = parse_day(&cells[6]) else {
            continue;
        };
        let Some(close) = close else {
            continue;
        };
        out.push(TgjuBar {
            day,
            open: open.unwrap_or(close),
            high: high.unwrap_or(close),
            low: low.unwrap_or(close),
            close,
        });
    }
    if out.is_empty() {
        out = profile_chart(client, slug).await?;
    }
    out.sort_by_key(|b| b.day);
    out.dedup_by_key(|b| b.day);
    Ok(out)
}

/// Close-only fallback: scrape `chartData` from the profile HTML.
pub async fn profile_chart(client: &YfClient, slug: &str) -> Result<Vec<TgjuBar>, YfError> {
    let url = client.tgju_profile().join(slug)?;
    let html = get_text(client, &url).await?;
    let re = Regex::new(r"chartData:\s*(\[\[.*?\]\])")
        .map_err(|err| YfError::InvalidData(format!("tgju chartData regex: {err}")))?;
    let Some(caps) = re.captures_iter(&html).last() else {
        return Err(YfError::MissingData(format!(
            "no chartData for {slug} at {url}"
        )));
    };
    let points: Vec<Value> = serde_json::from_str(&caps[1])?;
    let mut out = Vec::new();
    for point in points {
        let Some(cells) = point.as_array() else {
            continue;
        };
        if cells.len() < 2 {
            continue;
        }
        let Some(ms) = chart_timestamp_ms(&cells[0]) else {
            continue;
        };
        let Some(price) = parse_number(&cells[1]) else {
            continue;
        };
        let day = DateTime::from_timestamp_millis(ms)
            .unwrap_or_else(|| Utc.timestamp_opt(0, 0).single().unwrap_or_else(Utc::now))
            .date_naive();
        out.push(TgjuBar {
            day,
            open: price,
            high: price,
            low: price,
            close: price,
        });
    }
    out.sort_by_key(|b| b.day);
    out.dedup_by_key(|b| b.day);
    if out.is_empty() {
        return Err(YfError::MissingData(format!(
            "empty chartData for {slug} at {url}"
        )));
    }
    Ok(out)
}

fn chart_timestamp_ms(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
            .or_else(|| {
                n.as_f64().and_then(|f| {
                    if f.is_finite() && (0.0..=9_007_199_254_740_991.0).contains(&f) {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                        Some(f as i64)
                    } else {
                        None
                    }
                })
            }),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn parse_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let clean: String = s
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            if clean.is_empty() || clean == "-" || clean == "--" {
                return None;
            }
            clean.parse().ok()
        }
        _ => None,
    }
}

fn parse_day(value: &Value) -> Option<NaiveDate> {
    let text = match value {
        Value::String(s) => s.replace('-', "/"),
        Value::Number(n) => n.to_string().replace('-', "/"),
        _ => return None,
    };
    let parts: Vec<_> = text.trim().split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let year: i32 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_and_raw_slugs() {
        assert_eq!(slug_for("USD").as_deref(), Some("price_dollar_rl"));
        assert_eq!(slug_for("sekee").as_deref(), Some("sekee"));
        assert!(slug_for("فولاد").is_none());
        assert_eq!(slug_for("GOLD18").as_deref(), Some("geram18"));
    }

    #[test]
    fn parses_comma_grouped_numbers_and_slash_dates() {
        assert_eq!(
            parse_number(&Value::String("2,266,000".into())),
            Some(2_266_000.0)
        );
        assert_eq!(
            parse_day(&Value::String("2026/09/20".into())),
            NaiveDate::from_ymd_opt(2026, 9, 20)
        );
    }
}
