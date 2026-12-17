//! News articles for Iranian instruments (Codal filings + TSETMC supervisor messages).
//!
//! # Publish dates (`NewsArticle::published_at`)
//!
//! | Source | Upstream fields | Mapping |
//! |--------|-----------------|--------|
//! | Codal prepared | `publishDateTime_Gregorian`, else `publishDateTime_DEven` | Naive Gregorian wall time (or midnight on `dEven`) stored as `DateTime<Utc>` |
//! | Supervisor message | `dEven` + `hEven` (`HHMMSS`, default `0`) | Same civil time tagged `Utc` |
//!
//! Upstream strings/`hEven` are Tehran session wall times **without** an offset.
//! This module currently does **not** convert `Asia/Tehran → UTC`; the civil
//! Y-M-D H:M:S is kept and labeled `Utc`. [`crate::CalendarPref`] does not
//! affect news timestamps. See `docs/data-sources.md` § News dates.

use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use paft::market::news::NewsArticle;

use crate::core::{CallOptions, YfClient, YfError, YfResponse, with_call_options};
use crate::providers::tsetmc;
use crate::providers::tsetmc::wire::{MsgRow, PreparedDataRow};
use crate::resolve::resolve;

/// Default number of Codal prepared rows requested (matches `yfinance-ir`).
const DEFAULT_CODAL_TOP: u32 = 20;

/// A builder for fetching news articles for a specific symbol.
#[derive(Debug, Clone)]
pub struct NewsBuilder {
    client: YfClient,
    symbol: String,
    count: u32,
    options: CallOptions,
}

impl NewsBuilder {
    /// Creates a new [`NewsBuilder`] for a given symbol.
    #[must_use]
    pub fn new(client: &YfClient, symbol: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            symbol: symbol.into(),
            count: DEFAULT_CODAL_TOP,
            options: CallOptions::default(),
        }
    }

    crate::core::impl_call_option_setters!();

    pub(crate) fn with_options(mut self, options: CallOptions) -> Self {
        self.options = options;
        self
    }

    /// Sets the maximum number of Codal prepared filings to request.
    ///
    /// Supervisor messages are always returned in full when available.
    #[must_use]
    pub const fn count(mut self, count: u32) -> Self {
        self.count = count;
        self
    }

    /// Executes the request and fetches news articles.
    ///
    /// Combines Codal prepared filings and TSETMC supervisor messages, matching
    /// `yfinance-ir` `Ticker.news`. Either source may be empty if unavailable.
    ///
    /// Each [`NewsArticle::published_at`] is derived as described in the
    /// [module docs](self#publish-dates-newsarticlepublished_at).
    ///
    /// # Errors
    ///
    /// Returns [`YfError::Unsupported`] for non-TSETMC instruments, or resolve /
    /// transport / mapping failures that are not soft-missing data.
    pub async fn fetch(&self) -> Result<Vec<NewsArticle>, YfError> {
        Ok(self.fetch_with_diagnostics().await?.into_data())
    }

    /// Fetches news articles with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::fetch`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn fetch_with_diagnostics(&self) -> Result<YfResponse<Vec<NewsArticle>>, YfError> {
        with_call_options(self.options.clone(), || async {
            let instrument = resolve(&self.client, &self.symbol).await?;
            if !instrument.is_tsetmc() {
                return Err(YfError::Unsupported(
                    "news is only available for TSETMC instruments".into(),
                ));
            }

            let mut out = Vec::new();

            match tsetmc::codal_prepared(&self.client, &instrument.ins_code, self.count).await {
                Ok(letters) => {
                    for letter in letters {
                        if let Some(article) = map_codal_letter(&letter) {
                            out.push(article);
                        }
                    }
                }
                Err(
                    YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. },
                ) => {}
                Err(err) => return Err(err),
            }

            match tsetmc::messages(&self.client, &instrument.ins_code).await {
                Ok(messages) => {
                    for message in messages {
                        if let Some(article) = map_supervisor_message(&message) {
                            out.push(article);
                        }
                    }
                }
                Err(
                    YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. },
                ) => {}
                Err(err) => return Err(err),
            }

            Ok(YfResponse::new(out, crate::core::YfDiagnostics::new()))
        })
        .await
    }
}

fn map_codal_letter(letter: &PreparedDataRow) -> Option<NewsArticle> {
    let title = letter.title.as_deref()?.trim();
    if title.is_empty() {
        return None;
    }

    let published_at = letter
        .publish_date_time_gregorian
        .as_deref()
        .and_then(parse_gregorian_local)
        .or_else(|| letter.publish_date_time_d_even.and_then(deven_to_utc))?;

    let uuid = tracing_no_string(letter.tracing_no.as_ref())
        .or_else(|| letter.id.map(|id| id.to_string()))
        .unwrap_or_else(|| format!("codal-{published_at}-{title}"));

    Some(NewsArticle {
        uuid,
        title: title.to_owned(),
        publisher: letter
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        link: None,
        published_at,
        provider: (),
    })
}

fn map_supervisor_message(message: &MsgRow) -> Option<NewsArticle> {
    let title = message.tse_title.as_deref().unwrap_or("").trim().to_owned();
    let d_even = message.d_even?;
    let published_at = deven_to_utc_with_time(d_even, message.h_even.unwrap_or(0))?;

    let uuid = message
        .tse_msg_idn
        .map_or_else(|| format!("msg-{d_even}-{title}"), |id| id.to_string());

    Some(NewsArticle {
        uuid,
        title,
        publisher: Some("TSETMC".into()),
        link: None,
        published_at,
        provider: (),
    })
}

fn tracing_no_string(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn parse_gregorian_local(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    // TSETMC Codal prepared uses naive local wall times without offset, e.g. 2026-08-26T15:23:52.
    let naive = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S").ok()?;
    Some(Utc.from_utc_datetime(&naive))
}

fn deven_to_utc(d_even: i64) -> Option<DateTime<Utc>> {
    deven_to_utc_with_time(d_even, 0)
}

fn deven_to_utc_with_time(d_even: i64, h_even: i64) -> Option<DateTime<Utc>> {
    let year = i32::try_from(d_even / 10_000).ok()?;
    let month = u32::try_from((d_even / 100) % 100).ok()?;
    let day = u32::try_from(d_even % 100).ok()?;
    let date = NaiveDate::from_ymd_opt(year, month, day)?;

    let hour = u32::try_from(h_even / 10_000).ok()?;
    let minute = u32::try_from((h_even / 100) % 100).ok()?;
    let second = u32::try_from(h_even % 100).ok()?;
    let time = NaiveTime::from_hms_opt(hour.min(23), minute.min(59), second.min(59))
        .unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).expect("midnight"));

    Some(Utc.from_utc_datetime(&date.and_time(time)))
}
