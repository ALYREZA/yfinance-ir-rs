//! Multi-symbol history downloads (`yfinance_ir.download`).
//!
//! Each symbol runs a [`HistoryBuilder`] with shared settings, up to
//! [`DownloadConcurrency`] at a time. A failing symbol is reported in
//! [`DownloadResponse::failures`] while the others are still returned.

use chrono::{DateTime, Utc};
use futures::stream::{self, StreamExt};
use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::HistoryResponse;
use paft::money::Currency;

use crate::core::prefs::CalendarPref;
use crate::core::{
    CallOptions, DiagnosticsRecorder, ProjectionIssue, YfClient, YfError, YfResponse, YfWarning,
    with_call_options,
};
use crate::history::{HistoryBuilder, JalaliYmd};

/// Maximum number of per-symbol history requests a [`DownloadBuilder`] runs at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DownloadConcurrency(usize);

impl DownloadConcurrency {
    /// Default download concurrency.
    pub const DEFAULT: Self = Self(4);

    /// Build a validated concurrency limit.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] if `value` is zero.
    pub fn new(value: usize) -> Result<Self, YfError> {
        if value == 0 {
            return Err(YfError::InvalidParams(
                "download concurrency must be at least 1".into(),
            ));
        }
        Ok(Self(value))
    }

    /// The limit.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

impl Default for DownloadConcurrency {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// History for one successfully downloaded symbol.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DownloadEntry {
    /// Symbol as requested.
    pub symbol: String,
    /// Candles, actions and metadata.
    pub history: HistoryResponse,
}

/// A symbol whose history could not be fetched.
#[derive(Debug)]
#[non_exhaustive]
pub struct DownloadFailure {
    /// Symbol as requested.
    pub symbol: String,
    /// Why it failed.
    pub error: YfError,
}

/// Result of a multi-symbol download; entries and failures keep request order.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct DownloadResponse {
    /// Successful symbols.
    pub entries: Vec<DownloadEntry>,
    /// Failed symbols.
    pub failures: Vec<DownloadFailure>,
}

impl DownloadResponse {
    /// History for `symbol`, if it succeeded.
    #[must_use]
    pub fn get(&self, symbol: &str) -> Option<&HistoryResponse> {
        self.entries
            .iter()
            .find(|e| e.symbol == symbol)
            .map(|e| &e.history)
    }
}

/// Builder for downloading history of several symbols concurrently.
///
/// ```no_run
/// use yfinance_ir_rs::{DownloadBuilder, Range, YfClient};
///
/// # async fn run() -> Result<(), yfinance_ir_rs::YfError> {
/// let client = YfClient::default();
/// let out = DownloadBuilder::new(&client)
///     .symbols(["فولاد", "فملی", "شاخص کل"])
///     .range(Range::Y1)
///     .run()
///     .await?;
/// for failure in &out.failures {
///     eprintln!("{}: {}", failure.symbol, failure.error);
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct DownloadBuilder {
    client: YfClient,
    symbols: Vec<String>,
    range: Option<Range>,
    period: Option<(DateTime<Utc>, DateTime<Utc>)>,
    jalali: Option<(JalaliYmd, JalaliYmd)>,
    interval: Interval,
    auto_adjust: bool,
    back_adjust: bool,
    include_actions: bool,
    currency: Option<Currency>,
    calendar: Option<CalendarPref>,
    concurrency: DownloadConcurrency,
    options: CallOptions,
}

impl DownloadBuilder {
    /// Create an empty download (default: 6 months, daily, adjusted, with actions).
    #[must_use]
    pub fn new(client: &YfClient) -> Self {
        Self {
            client: client.clone(),
            symbols: Vec::new(),
            range: Some(Range::M6),
            period: None,
            jalali: None,
            interval: Interval::D1,
            auto_adjust: true,
            back_adjust: false,
            include_actions: true,
            currency: None,
            calendar: None,
            concurrency: DownloadConcurrency::DEFAULT,
            options: CallOptions::default(),
        }
    }

    crate::core::impl_call_option_setters!();

    /// Replace the symbol list.
    #[must_use]
    pub fn symbols<I, S>(mut self, syms: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.symbols = syms.into_iter().map(Into::into).collect();
        self
    }

    /// Append one symbol.
    #[must_use]
    pub fn add_symbol(mut self, sym: impl Into<String>) -> Self {
        self.symbols.push(sym.into());
        self
    }

    /// Relative lookback range (clears absolute bounds).
    #[must_use]
    pub const fn range(mut self, range: Range) -> Self {
        self.range = Some(range);
        self.period = None;
        self.jalali = None;
        self
    }

    /// Absolute `[start, end)` window in UTC.
    #[must_use]
    pub const fn between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        self.period = Some((start, end));
        self.range = None;
        self.jalali = None;
        self
    }

    /// Absolute `[start, end)` window with Jalali dates.
    #[must_use]
    pub const fn between_jalali(
        mut self,
        start_year: i32,
        start_month: u32,
        start_day: u32,
        end_year: i32,
        end_month: u32,
        end_day: u32,
    ) -> Self {
        self.jalali = Some((
            (start_year, start_month, start_day),
            (end_year, end_month, end_day),
        ));
        self.range = None;
        self.period = None;
        self
    }

    /// Bar interval (see [`HistoryBuilder::interval`]).
    #[must_use]
    pub const fn interval(mut self, interval: Interval) -> Self {
        self.interval = interval;
        self
    }

    /// Reverse-adjust prices for corporate actions (default `true`).
    #[must_use]
    pub const fn auto_adjust(mut self, yes: bool) -> Self {
        self.auto_adjust = yes;
        if yes {
            self.back_adjust = false;
        }
        self
    }

    /// Back-adjust prices (adjusted OHL, raw Close). See [`HistoryBuilder::back_adjust`].
    #[must_use]
    pub const fn back_adjust(mut self, yes: bool) -> Self {
        self.back_adjust = yes;
        if yes {
            self.auto_adjust = true;
        }
        self
    }

    /// Include dividends and splits (default `true`).
    #[must_use]
    pub const fn actions(mut self, yes: bool) -> Self {
        self.include_actions = yes;
        self
    }

    /// Display currency override (`IRR` / `IRT`).
    #[must_use]
    pub fn currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// Calendar preference override.
    #[must_use]
    pub const fn calendar(mut self, calendar: CalendarPref) -> Self {
        self.calendar = Some(calendar);
        self
    }

    /// Maximum concurrent symbol requests (default 4).
    #[must_use]
    pub const fn concurrency(mut self, concurrency: DownloadConcurrency) -> Self {
        self.concurrency = concurrency;
        self
    }

    fn unique_symbols(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for sym in &self.symbols {
            let trimmed = sym.trim();
            if !trimmed.is_empty() && !out.iter().any(|s| s == trimmed) {
                out.push(trimmed.to_owned());
            }
        }
        out
    }

    fn history_for(&self, symbol: &str) -> HistoryBuilder {
        let mut hb = HistoryBuilder::new(&self.client, symbol)
            .interval(self.interval)
            .auto_adjust(self.auto_adjust)
            .back_adjust(self.back_adjust)
            .actions(self.include_actions)
            .with_options(self.options.clone());
        if let Some(((sy, sm, sd), (ey, em, ed))) = self.jalali {
            hb = hb.between_jalali(sy, sm, sd, ey, em, ed);
        } else if let Some((start, end)) = self.period {
            hb = hb.between(start, end);
        } else {
            hb = hb.range(self.range.unwrap_or(Range::M6));
        }
        if let Some(currency) = &self.currency {
            hb = hb.currency(currency.clone());
        }
        if let Some(calendar) = self.calendar {
            hb = hb.calendar(calendar);
        }
        hb
    }

    /// Fetch every symbol; per-symbol failures are collected, not raised.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] when no symbols were given, or
    /// [`YfError::DataQuality`] in strict mode when a symbol fails.
    pub async fn run(&self) -> Result<DownloadResponse, YfError> {
        Ok(self.run_with_diagnostics().await?.into_data())
    }

    /// Like [`Self::run`], but returns suppressed per-symbol failures as diagnostics.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] when no symbols were given, or
    /// [`YfError::DataQuality`] in strict mode when a symbol fails.
    pub async fn run_with_diagnostics(&self) -> Result<YfResponse<DownloadResponse>, YfError> {
        with_call_options(self.options.clone(), || async {
            let symbols = self.unique_symbols();
            if symbols.is_empty() {
                return Err(YfError::InvalidParams("no symbols specified".into()));
            }
            let mut results: Vec<(usize, String, Result<HistoryResponse, YfError>)> =
                stream::iter(symbols.into_iter().enumerate())
                    .map(|(index, symbol)| {
                        let hb = self.history_for(&symbol);
                        async move { (index, symbol, hb.fetch_full().await) }
                    })
                    .buffer_unordered(self.concurrency.get())
                    .collect()
                    .await;
            results.sort_unstable_by_key(|(index, _, _)| *index);

            let mut recorder = DiagnosticsRecorder::new(self.options.data_quality());
            let mut response = DownloadResponse::default();
            for (_, symbol, result) in results {
                match result {
                    Ok(history) => response.entries.push(DownloadEntry { symbol, history }),
                    Err(error) => {
                        recorder.record(YfWarning::SuppressedError {
                            endpoint: "download",
                            operation: "history",
                            error: format!("{symbol}: {error}"),
                        })?;
                        recorder.record(YfWarning::DroppedItem {
                            endpoint: "download",
                            item: "symbol",
                            key: Some(symbol.clone()),
                            reason: ProjectionIssue::ProviderError {
                                message: error.to_string(),
                            },
                        })?;
                        response.failures.push(DownloadFailure { symbol, error });
                    }
                }
            }
            Ok(recorder.finish(response))
        })
        .await
    }
}
