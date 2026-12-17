//! Historical OHLCV builders for Iranian instruments.
//!
//! Daily bars come from each source's daily feed (TSETMC equities / funds / bonds /
//! options, TSETMC indices, SCI CPI, TGJU FX/gold/coin, crypto UDF). Longer candles
//! (`5d`, `1wk`, `1mo`, `3mo`, `6mo`, `1y`, `2y`, `5y`, `10y`) are rolled up from
//! those daily bars. TSETMC intraday bars, from one second through twelve hours,
//! are rebuilt from the trade feed. Prices are reverse-adjusted client-side for
//! corporate actions, matching `yfinance_ir.history`.

pub(crate) mod adjust;
pub(crate) mod intraday;
pub(crate) mod resample;

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::{
    AdjustmentAnchor, Candle, CorporateActionAdjustmentCauses, HistoryMeta, HistoryResponse, Ohlc,
    OhlcPriceBasis, PriceBasis,
};
use paft::money::Currency;

use crate::core::prefs::{CalendarPref, DisplayCurrency};
use crate::core::{
    CallOptions, YfClient, YfError, YfResponse, currency_from_code, deven_to_date,
    jalali_to_gregorian, no_currency, period_start, price_amount_from_f64, price_amount_from_rial,
    quantity_from_f64, resolve_display_currency, with_call_options,
};
use crate::providers::{crypto, sci, tgju, tsetmc};
use crate::resolve::{DataSource, InstrumentKind, ResolvedInstrument, resolve};

use adjust::{CorporateActions, actions_to_paft, adjust_factors, corporate_events, on_next_bar};

const TEHRAN_UTC_OFFSET_SECONDS: i64 = 3 * 3600 + 30 * 60;

/// Jalali `(year, month, day)` triple.
pub(crate) type JalaliYmd = (i32, u32, u32);

/// Fluent builder for a single-symbol history request.
///
/// ```no_run
/// use yfinance_ir_rs::{CalendarPref, Currency, HistoryBuilder, Interval, YfClient};
///
/// # async fn run() -> Result<(), yfinance_ir_rs::YfError> {
/// let client = YfClient::default();
/// let candles = HistoryBuilder::new(&client, "فولاد")
///     .between_jalali(1403, 1, 1, 1403, 7, 1)
///     .currency(Currency::other("IRT").expect("valid code"))
///     .calendar(CalendarPref::Jalali)
///     .interval(Interval::D1)
///     .fetch()
///     .await?;
/// # let _ = candles;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct HistoryBuilder {
    client: YfClient,
    symbol: String,
    range: Option<Range>,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    jalali_window: Option<(JalaliYmd, JalaliYmd)>,
    interval: Interval,
    auto_adjust: bool,
    back_adjust: bool,
    include_actions: bool,
    currency: Option<Currency>,
    calendar: Option<CalendarPref>,
    options: CallOptions,
}

impl HistoryBuilder {
    /// Create a history builder for `symbol` (default: 6 months of daily bars,
    /// auto-adjusted, actions included, client display prefs).
    #[must_use]
    pub fn new(client: &YfClient, symbol: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            symbol: symbol.into(),
            range: Some(Range::M6),
            start: None,
            end: None,
            jalali_window: None,
            interval: Interval::D1,
            auto_adjust: true,
            back_adjust: false,
            include_actions: true,
            currency: None,
            calendar: None,
            options: CallOptions::default(),
        }
    }

    crate::core::impl_call_option_setters!();

    pub(crate) fn with_options(mut self, options: CallOptions) -> Self {
        self.options = options;
        self
    }

    /// Select a relative lookback range (clears absolute bounds).
    ///
    /// Day-and-longer values are `1d`, `5d`, `1mo`, `3mo`, `6mo`, `1y`, `2y`,
    /// `5y`, `10y`, `ytd` and `max`. Sub-day values are `1m`, `2m`, `5m`, `10m`,
    /// `15m`, `30m`, `1h`, `4h`, `6h`, `8h` and `12h`; those keep candles whose
    /// timestamp falls in that many seconds before the request.
    ///
    /// [`Range::Ytd`] starts on 1 January ([`CalendarPref::Gregorian`]) or on
    /// 1 Farvardin ([`CalendarPref::Jalali`]).
    #[must_use]
    pub const fn range(mut self, range: Range) -> Self {
        self.range = Some(range);
        self.start = None;
        self.end = None;
        self.jalali_window = None;
        self
    }

    /// Select an absolute `[start, end)` window in UTC (clears relative range).
    #[must_use]
    pub const fn between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        self.start = Some(start);
        self.end = Some(end);
        self.range = None;
        self.jalali_window = None;
        self
    }

    /// Select an absolute `[start, end)` window with Jalali calendar dates.
    ///
    /// Dates are validated when the request runs; an impossible Jalali date yields
    /// [`YfError::InvalidData`].
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub const fn between_jalali(
        mut self,
        start_year: i32,
        start_month: u32,
        start_day: u32,
        end_year: i32,
        end_month: u32,
        end_day: u32,
    ) -> Self {
        self.jalali_window = Some((
            (start_year, start_month, start_day),
            (end_year, end_month, end_day),
        ));
        self.start = None;
        self.end = None;
        self.range = None;
        self
    }

    /// Bar interval (the chart's candle size). The lookback window is [`Self::range`].
    ///
    /// TSETMC stocks, ETFs, bonds and options:
    ///
    /// * Intraday, at most 92 days per call, clock-aligned to Tehran midnight:
    ///   `1s` `2s` `3s` `5s` `6s` `10s` `15s` `30s` `90s`, `1m` `2m` `3m` `5m` `6m`
    ///   `10m` `15m` `30m` `90m`, `1h` `2h` `3h` `4h` `6h` `8h` `12h`.
    /// * `1d`, plus candles rolled up from the daily series: `5d`, `1wk`
    ///   (Saturday–Friday, the Tehran trading week), `1mo`, `3mo`, `6mo`, `1y`
    ///   (`12M` on a chart), `2y`, `5y` and `10y`. Month and longer buckets use
    ///   Gregorian boundaries.
    ///
    /// Indices support `1d` and the same rolled-up candles. They have no intraday
    /// bars. SCI CPI supports `1d` and `1mo`, both of which return the monthly series.
    #[must_use]
    pub const fn interval(mut self, interval: Interval) -> Self {
        self.interval = interval;
        self
    }

    /// When true, OHLC prices are reverse-adjusted for corporate actions.
    ///
    /// Cleared when [`Self::back_adjust`] is enabled.
    #[must_use]
    pub const fn auto_adjust(mut self, yes: bool) -> Self {
        self.auto_adjust = yes;
        if yes {
            self.back_adjust = false;
        }
        self
    }

    /// Back-adjust prices: adjusted Open/High/Low, raw Close (from `close_unadj`).
    ///
    /// Implies corporate-action adjustment for OHL. Overrides [`Self::auto_adjust`].
    #[must_use]
    pub const fn back_adjust(mut self, yes: bool) -> Self {
        self.back_adjust = yes;
        if yes {
            self.auto_adjust = true;
        }
        self
    }

    /// When true, dividends and splits are included in [`HistoryResponse::actions`].
    #[must_use]
    pub const fn actions(mut self, yes: bool) -> Self {
        self.include_actions = yes;
        self
    }

    /// Override the display currency (`IRR` or `IRT`); defaults to the client pref.
    #[must_use]
    pub fn currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// Override the calendar preference; defaults to the client pref.
    #[must_use]
    pub const fn calendar(mut self, calendar: CalendarPref) -> Self {
        self.calendar = Some(calendar);
        self
    }

    /// Fetch candles only.
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures.
    pub async fn fetch(&self) -> Result<Vec<Candle>, YfError> {
        Ok(self.fetch_full().await?.candles)
    }

    /// Fetch candles with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::fetch`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn fetch_with_diagnostics(&self) -> Result<YfResponse<Vec<Candle>>, YfError> {
        Ok(self.fetch_full_with_diagnostics().await?.map(|r| r.candles))
    }

    /// Fetch candles, actions, and metadata.
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for interval/provider combinations without data
    /// (e.g. intraday index bars), [`YfError::InvalidParams`] for invalid windows, or
    /// resolve / transport / mapping failures.
    pub async fn fetch_full(&self) -> Result<HistoryResponse, YfError> {
        Ok(self.fetch_full_with_diagnostics().await?.into_data())
    }

    /// Fetch candles, actions, and metadata with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::fetch_full`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn fetch_full_with_diagnostics(
        &self,
    ) -> Result<YfResponse<HistoryResponse>, YfError> {
        with_call_options(self.options.clone(), || async {
            let instrument = resolve(&self.client, &self.symbol).await?;
            let mut response = self.fetch_resolved(&instrument).await?;
            if self.back_adjust {
                apply_back_adjust(&mut response);
            }
            Ok(YfResponse::new(response, crate::core::YfDiagnostics::new()))
        })
        .await
    }

    pub(crate) async fn fetch_resolved(
        &self,
        instrument: &ResolvedInstrument,
    ) -> Result<HistoryResponse, YfError> {
        let now = Utc::now();
        let display = self.display_currency()?;
        let window = self.window(now)?;
        let intraday = intraday::bucket_seconds(self.interval);

        match (instrument.source, instrument.kind) {
            (DataSource::Tsetmc, InstrumentKind::Index) => {
                if intraday.is_some() {
                    return Err(YfError::Unsupported(format!(
                        "interval {:?} is not supported for an index: TSETMC publishes no index trades",
                        self.interval
                    )));
                }
                if self.interval != Interval::D1 && !resample::is_higher_timeframe(self.interval) {
                    return Err(unsupported_interval(self.interval, "TSETMC index"));
                }
                fetch_index_daily(&self.client, instrument, self.interval, window).await
            }
            (
                DataSource::Tsetmc,
                InstrumentKind::Equity
                | InstrumentKind::Etf
                | InstrumentKind::Bond
                | InstrumentKind::Option,
            ) => {
                if self.interval == Interval::D1 || resample::is_higher_timeframe(self.interval) {
                    fetch_tsetmc_daily(&self.client, instrument, self, window, display).await
                } else if let Some(bucket) = intraday {
                    fetch_tsetmc_intraday(
                        &self.client,
                        instrument,
                        self,
                        window,
                        display,
                        bucket,
                        now,
                    )
                    .await
                } else {
                    Err(unsupported_interval(self.interval, "TSETMC"))
                }
            }
            (DataSource::Sci, _) => {
                if !matches!(self.interval, Interval::D1 | Interval::M1) {
                    return Err(unsupported_interval(self.interval, "SCI"));
                }
                fetch_sci_monthly(&self.client, instrument, window).await
            }
            (DataSource::Tgju, _) => {
                if self.interval != Interval::D1 {
                    return Err(unsupported_interval(self.interval, "TGJU"));
                }
                fetch_tgju_daily(&self.client, instrument, window, display).await
            }
            (source, _) if source.is_world() => {
                crate::providers::world::fetch_history(
                    &self.client,
                    instrument,
                    self.interval,
                    window,
                    now,
                )
                .await
            }
            (DataSource::Crypto, _) => {
                let timeframe = match self.interval {
                    Interval::D1 => "1d",
                    Interval::I1h => "1h",
                    other => {
                        return Err(unsupported_interval(other, "crypto"));
                    }
                };
                fetch_crypto(&self.client, instrument, timeframe, window, display).await
            }
            (source, kind) => Err(YfError::Unsupported(format!(
                "history is not available for {kind:?} instruments from {source:?}"
            ))),
        }
    }

    pub(crate) fn display_currency(&self) -> Result<DisplayCurrency, YfError> {
        resolve_display_currency(self.currency.as_ref(), self.client.display_currency())
    }

    pub(crate) fn calendar_pref(&self) -> CalendarPref {
        self.calendar.unwrap_or_else(|| self.client.calendar())
    }

    /// `[start, end)` dates of the request (`None` = unbounded).
    ///
    /// `now` is the request clock. Day ranges use its Tehran calendar date.
    /// Sub-day ranges also set [`Window::instants`] to `[now - span, now)`.
    pub(crate) fn window(&self, now: DateTime<Utc>) -> Result<Window, YfError> {
        let today = now.with_timezone(&chrono_tz::Asia::Tehran).date_naive();
        if let Some((s, e)) = self.jalali_window {
            let start = jalali_to_gregorian(s.0, s.1, s.2)?;
            let end = jalali_to_gregorian(e.0, e.1, e.2)?;
            if end <= start {
                return Err(YfError::InvalidParams(
                    "history end must be after start".into(),
                ));
            }
            return Ok(Window {
                start: Some(start),
                end: Some(end),
                instants: None,
            });
        }
        if let (Some(start), Some(end)) = (self.start, self.end) {
            if end <= start {
                return Err(YfError::InvalidParams(
                    "history end must be after start".into(),
                ));
            }
            return Ok(Window {
                start: Some(start.date_naive()),
                end: Some(
                    end.date_naive()
                        .succ_opt()
                        .unwrap_or_else(|| end.date_naive()),
                ),
                instants: Some((start, end)),
            });
        }
        let range = self.range.unwrap_or(Range::Max);
        if let Some(seconds) = subday_seconds(range) {
            let start = now - chrono::Duration::seconds(seconds);
            let start_day = start.with_timezone(&chrono_tz::Asia::Tehran).date_naive();
            return Ok(Window {
                start: Some(start_day),
                end: today.succ_opt(),
                instants: Some((start, now)),
            });
        }
        let token = range_token(range)?;
        Ok(Window {
            start: period_start(token, today, self.calendar_pref())?,
            end: None,
            instants: None,
        })
    }
}

/// Seconds covered by a sub-day [`Range`]. Longer ranges return `None`.
const fn subday_seconds(range: Range) -> Option<i64> {
    match range {
        Range::I1m => Some(60),
        Range::I2m => Some(120),
        Range::I5m => Some(300),
        Range::I10m => Some(600),
        Range::I15m => Some(900),
        Range::I30m => Some(1_800),
        Range::I1h => Some(3_600),
        Range::I4h => Some(14_400),
        Range::I6h => Some(21_600),
        Range::I8h => Some(28_800),
        Range::I12h => Some(43_200),
        _ => None,
    }
}

/// Request window: day bounds (`end` exclusive) plus exact instants for `between`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    pub instants: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

impl Window {
    fn contains_day(&self, day: NaiveDate) -> bool {
        self.start.is_none_or(|s| day >= s) && self.end.is_none_or(|e| day < e)
    }

    fn contains_ts(&self, ts: DateTime<Utc>) -> bool {
        self.instants.is_none_or(|(s, e)| ts >= s && ts < e)
    }
}

fn unsupported_interval(interval: Interval, provider: &str) -> YfError {
    YfError::Unsupported(format!(
        "interval {interval:?} is not supported for a {provider} instrument"
    ))
}

fn range_token(range: Range) -> Result<&'static str, YfError> {
    Ok(match range {
        Range::D1 => "1d",
        Range::D5 => "5d",
        Range::M1 => "1mo",
        Range::M3 => "3mo",
        Range::M6 => "6mo",
        Range::Y1 => "1y",
        Range::Y2 => "2y",
        Range::Y5 => "5y",
        Range::Y10 => "10y",
        Range::Ytd => "ytd",
        Range::Max => "max",
        other => {
            return Err(YfError::Unsupported(format!(
                "range {other:?} is not supported"
            )));
        }
    })
}

const fn tehran_meta() -> HistoryMeta {
    HistoryMeta {
        timezone: Some(chrono_tz::Asia::Tehran),
        utc_offset_seconds: Some(TEHRAN_UTC_OFFSET_SECONDS),
    }
}

const fn utc_meta() -> HistoryMeta {
    HistoryMeta {
        timezone: Some(chrono_tz::UTC),
        utc_offset_seconds: Some(0),
    }
}

fn midnight_utc(day: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&day.and_time(chrono::NaiveTime::MIN))
}

const fn empty_response() -> HistoryResponse {
    HistoryResponse {
        candles: Vec::new(),
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(tehran_meta()),
        provider: (),
    }
}

const fn adjusted_basis(adjusted: bool) -> OhlcPriceBasis {
    if adjusted {
        OhlcPriceBasis::uniform(PriceBasis::CorporateActionAdjusted {
            anchor: AdjustmentAnchor::ProviderLatestBasis,
            causes: CorporateActionAdjustmentCauses::splits()
                .union(CorporateActionAdjustmentCauses::dividends()),
        })
    } else {
        OhlcPriceBasis::raw()
    }
}

fn apply_back_adjust(response: &mut HistoryResponse) {
    for candle in &mut response.candles {
        if let Some(raw_close) = candle.close_unadj.as_ref() {
            candle.ohlc.close = raw_close.clone();
        }
    }
    let (open, high, low, _) = response.price_basis.fields();
    response.price_basis = OhlcPriceBasis::per_field(*open, *high, *low, PriceBasis::raw());
}

/// One raw bar (Rial prices) before adjustment and display scaling.
#[derive(Clone, Copy)]
struct RawBar {
    day: NaiveDate,
    ts: DateTime<Utc>,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    /// Close before corporate-action scaling. Equals `close` until a roll-up
    /// adjusts sessions individually.
    close_unadj: f64,
    volume: f64,
}

/// Adjust, scale and tag raw bars; `div_on_bars` / `split_on_bars` align with `bars`.
fn assemble(
    bars: &[RawBar],
    corporate: &CorporateActions,
    div_on_bars: &[f64],
    split_on_bars: &[f64],
    req: &HistoryBuilder,
    window: Window,
    display: DisplayCurrency,
) -> Result<HistoryResponse, YfError> {
    let days: Vec<NaiveDate> = bars.iter().map(|b| b.day).collect();
    let factors = adjust_factors(&days, &corporate.ratios);
    let currency = display.to_currency()?;

    let mut candles = Vec::new();
    let mut kept_days = Vec::new();
    let mut kept_divs = Vec::new();
    let mut kept_splits = Vec::new();
    for (i, bar) in bars.iter().enumerate() {
        if !window.contains_day(bar.day) || !window.contains_ts(bar.ts) {
            continue;
        }
        let scale = if req.auto_adjust { factors[i] } else { 1.0 };
        let price = |v: f64| price_amount_from_rial(v * scale, display);
        let (Some(open), Some(high), Some(low), Some(close)) = (
            price(bar.open),
            price(bar.high),
            price(bar.low),
            price(bar.close),
        ) else {
            continue;
        };
        candles.push(Candle {
            ts: bar.ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(open, high, low, close),
            close_unadj: price_amount_from_rial(bar.close_unadj, display),
            volume: quantity_from_f64(bar.volume),
            provider: (),
        });
        kept_days.push(bar.day);
        kept_divs.push(div_on_bars[i]);
        kept_splits.push(split_on_bars[i]);
    }

    let actions = if req.include_actions {
        actions_to_paft(&kept_days, &kept_divs, &kept_splits, display)?
    } else {
        Vec::new()
    };

    Ok(HistoryResponse {
        candles,
        actions,
        price_basis: adjusted_basis(req.auto_adjust && !corporate.ratios.is_empty()),
        meta: Some(tehran_meta()),
        provider: (),
    })
}

async fn fetch_tsetmc_daily(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    req: &HistoryBuilder,
    window: Window,
    display: DisplayCurrency,
) -> Result<HistoryResponse, YfError> {
    let mut codes = instrument.alt_ins_codes.clone();
    codes.push(instrument.ins_code.clone());

    // Primary InsCode is fetched last so it wins on overlapping dates.
    let mut by_date = BTreeMap::new();
    for code in &codes {
        match tsetmc::closing_price_daily_list(client, code, 0).await {
            Ok(rows) => {
                for row in rows {
                    by_date.insert(row.d_even, row);
                }
            }
            Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {}
            Err(err) => return Err(err),
        }
    }
    if by_date.is_empty() {
        return Ok(empty_response());
    }

    let mut bars = Vec::new();
    for row in by_date.into_values() {
        let volume = row.q_tot_tran5_j.unwrap_or(0.0);
        let count = row.z_tot_tran.unwrap_or(0.0);
        // Non-trading calendar rows carry zero volume and zero trade count.
        if volume == 0.0 && count == 0.0 {
            continue;
        }
        let (Some(open), Some(high), Some(low), Some(close)) =
            (row.price_first, row.price_max, row.price_min, row.p_closing)
        else {
            continue;
        };
        let day = deven_to_date(row.d_even)?;
        bars.push(RawBar {
            day,
            ts: midnight_utc(day),
            open,
            high,
            low,
            close,
            close_unadj: close,
            volume,
        });
    }

    let corporate = corporate_events(client, instrument).await?;
    let days: Vec<NaiveDate> = bars.iter().map(|b| b.day).collect();
    let divs = on_next_bar(&days, &corporate.dividends);
    let splits = on_next_bar(&days, &corporate.splits);
    if resample::is_higher_timeframe(req.interval) {
        return assemble_higher(&bars, &corporate, &divs, &splits, req, window, display);
    }
    assemble(&bars, &corporate, &divs, &splits, req, window, display)
}

/// Scale each session, roll the sessions up, then tag the buckets.
fn assemble_higher(
    bars: &[RawBar],
    corporate: &CorporateActions,
    divs: &[f64],
    splits: &[f64],
    req: &HistoryBuilder,
    window: Window,
    display: DisplayCurrency,
) -> Result<HistoryResponse, YfError> {
    let days: Vec<NaiveDate> = bars.iter().map(|b| b.day).collect();
    let factors = adjust_factors(&days, &corporate.ratios);
    let scaled: Vec<RawBar> = bars
        .iter()
        .enumerate()
        .map(|(i, bar)| {
            let scale = if req.auto_adjust { factors[i] } else { 1.0 };
            RawBar {
                open: bar.open * scale,
                high: bar.high * scale,
                low: bar.low * scale,
                close: bar.close * scale,
                ..*bar
            }
        })
        .collect();
    let mut kept_bars = Vec::new();
    let mut kept_divs = Vec::new();
    let mut kept_splits = Vec::new();
    for bucket in resample::aggregate(&scaled, divs, splits, req.interval) {
        if !resample::overlaps(&window, &bucket) {
            continue;
        }
        kept_divs.push(bucket.dividend);
        kept_splits.push(bucket.split);
        kept_bars.push(bucket.to_bar());
    }
    let mut flat = req.clone();
    flat.auto_adjust = false;
    let mut response = assemble(
        &kept_bars,
        corporate,
        &kept_divs,
        &kept_splits,
        &flat,
        Window {
            start: None,
            end: None,
            instants: None,
        },
        display,
    )?;
    response.price_basis = adjusted_basis(req.auto_adjust && !corporate.ratios.is_empty());
    Ok(response)
}

async fn fetch_tsetmc_intraday(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    req: &HistoryBuilder,
    window: Window,
    display: DisplayCurrency,
    bucket: u32,
    now: DateTime<Utc>,
) -> Result<HistoryResponse, YfError> {
    // Same request clock that built `window`. A second `Utc::now()` could cross
    // Tehran midnight and push an open-ended range past the 92-day cap.
    let today = now.with_timezone(&chrono_tz::Asia::Tehran).date_naive();
    let (first, last) = intraday::window(window.start, window.end, today)?;
    let (raw, sessions) = intraday::bars(client, instrument, first, last, bucket).await?;
    if raw.is_empty() {
        return Ok(empty_response());
    }
    let mut bars = Vec::with_capacity(raw.len());
    for bar in raw {
        let ts = chrono_tz::Asia::Tehran
            .from_local_datetime(&bar.start)
            .earliest()
            .ok_or_else(|| YfError::InvalidData(format!("bad Tehran time {}", bar.start)))?
            .with_timezone(&Utc);
        bars.push(RawBar {
            day: bar.start.date(),
            ts,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            close_unadj: bar.close,
            volume: bar.volume,
        });
    }
    let corporate = corporate_events(client, instrument).await?;
    let days: Vec<NaiveDate> = bars.iter().map(|b| b.day).collect();
    let divs = intraday::on_session_then_bar(&sessions, &days, &corporate.dividends);
    let splits = intraday::on_session_then_bar(&sessions, &days, &corporate.splits);
    assemble(&bars, &corporate, &divs, &splits, req, window, display)
}

/// Index candles: TSETMC publishes close/high/low only, so `Open = Close`; no volume.
async fn fetch_index_daily(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    interval: Interval,
    window: Window,
) -> Result<HistoryResponse, YfError> {
    let rows = tsetmc::index_history(client, &instrument.ins_code).await?;
    let mut by_date = BTreeMap::new();
    for row in rows {
        if let Some(d) = row.d_even {
            by_date.insert(d, row);
        }
    }
    let mut sessions = Vec::new();
    for (d_even, row) in by_date {
        let (Some(close), Some(high), Some(low)) = (
            row.x_niv_inu_cl_mres_ibs,
            row.x_niv_inu_ph_mres_ibs,
            row.x_niv_inu_pb_mres_ibs,
        ) else {
            continue;
        };
        let day = deven_to_date(d_even)?;
        sessions.push(RawBar {
            day,
            ts: midnight_utc(day),
            open: close,
            high,
            low,
            close,
            close_unadj: close,
            volume: 0.0,
        });
    }
    let currency = no_currency()?;
    let mut candles = Vec::new();
    if resample::is_higher_timeframe(interval) {
        for bucket in resample::aggregate(&sessions, &[], &[], interval) {
            if !resample::overlaps(&window, &bucket) {
                continue;
            }
            let (Some(open), Some(high), Some(low), Some(close)) = (
                price_amount_from_f64(bucket.open),
                price_amount_from_f64(bucket.high),
                price_amount_from_f64(bucket.low),
                price_amount_from_f64(bucket.close),
            ) else {
                continue;
            };
            candles.push(Candle {
                ts: midnight_utc(bucket.start),
                currency: currency.clone(),
                ohlc: Ohlc::new(open, high, low, close),
                close_unadj: None,
                volume: None,
                provider: (),
            });
        }
    } else {
        for bar in sessions {
            if !window.contains_day(bar.day) || !window.contains_ts(bar.ts) {
                continue;
            }
            let (Some(close), Some(high), Some(low)) = (
                price_amount_from_f64(bar.close),
                price_amount_from_f64(bar.high),
                price_amount_from_f64(bar.low),
            ) else {
                continue;
            };
            candles.push(Candle {
                ts: bar.ts,
                currency: currency.clone(),
                ohlc: Ohlc::new(close.clone(), high, low, close),
                close_unadj: None,
                volume: None,
                provider: (),
            });
        }
    }
    Ok(HistoryResponse {
        candles,
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(tehran_meta()),
        provider: (),
    })
}

/// TGJU daily FX / gold / coin bars (Rial wire → display currency). No volume.
async fn fetch_tgju_daily(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    window: Window,
    display: DisplayCurrency,
) -> Result<HistoryResponse, YfError> {
    let rows = tgju::history(client, &instrument.ins_code).await?;
    let currency = display.to_currency()?;
    let mut candles = Vec::new();
    for bar in rows {
        let ts = midnight_utc(bar.day);
        if !window.contains_day(bar.day) || !window.contains_ts(ts) {
            continue;
        }
        let (Some(open), Some(high), Some(low), Some(close)) = (
            price_amount_from_rial(bar.open, display),
            price_amount_from_rial(bar.high, display),
            price_amount_from_rial(bar.low, display),
            price_amount_from_rial(bar.close, display),
        ) else {
            continue;
        };
        candles.push(Candle {
            ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(open, high, low, close),
            close_unadj: price_amount_from_rial(bar.close, display),
            volume: None,
            provider: (),
        });
    }
    Ok(HistoryResponse {
        candles,
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(tehran_meta()),
        provider: (),
    })
}

/// Crypto UDF bars. Rial-quoted pairs are Toman on the wire (×10 → Rial, then display).
async fn fetch_crypto(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    timeframe: &str,
    window: Window,
    display: DisplayCurrency,
) -> Result<HistoryResponse, YfError> {
    let pair = crypto::Pair::parse(&instrument.ins_code).ok_or_else(|| {
        YfError::InvalidParams(format!("bad crypto pair: {}", instrument.ins_code))
    })?;
    let rows = crypto::ohlcv(client, &instrument.ins_code, window.start, timeframe).await?;
    let rial_quote = pair.is_rial_quote();
    let currency = if rial_quote {
        display.to_currency()?
    } else {
        currency_from_code(&pair.quote)?
    };
    let mut candles = Vec::new();
    for bar in rows {
        let ts = if timeframe == "1d" {
            crypto::daily_ts(bar.ts_ms)
        } else {
            DateTime::from_timestamp_millis(bar.ts_ms).unwrap_or_else(Utc::now)
        };
        let day = ts.date_naive();
        if !window.contains_day(day) || !window.contains_ts(ts) {
            continue;
        }
        let scale = |v: f64| {
            if rial_quote {
                price_amount_from_rial(crypto::to_rial(v, crypto::PriceUnit::Toman), display)
            } else {
                price_amount_from_f64(v)
            }
        };
        let (Some(open), Some(high), Some(low), Some(close)) = (
            scale(bar.open),
            scale(bar.high),
            scale(bar.low),
            scale(bar.close),
        ) else {
            continue;
        };
        candles.push(Candle {
            ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(open, high, low, close),
            close_unadj: scale(bar.close),
            volume: quantity_from_f64(bar.volume),
            provider: (),
        });
    }
    Ok(HistoryResponse {
        candles,
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(utc_meta()),
        provider: (),
    })
}

/// CPI candles: one monthly level, so `O = H = L = C`; no volume.
async fn fetch_sci_monthly(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    window: Window,
) -> Result<HistoryResponse, YfError> {
    let series = sci::series(client, &instrument.ins_code).await?;
    let currency = no_currency()?;
    let mut candles = Vec::new();
    for (day, level) in series.observations {
        let ts = midnight_utc(day);
        if !window.contains_day(day) || !window.contains_ts(ts) {
            continue;
        }
        let Some(price) = price_amount_from_f64(level) else {
            continue;
        };
        candles.push(Candle {
            ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(price.clone(), price.clone(), price.clone(), price),
            close_unadj: None,
            volume: None,
            provider: (),
        });
    }
    Ok(HistoryResponse {
        candles,
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(tehran_meta()),
        provider: (),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder() -> HistoryBuilder {
        HistoryBuilder::new(&YfClient::default(), "فولاد")
    }

    fn tehran_noon(day: NaiveDate) -> DateTime<Utc> {
        chrono_tz::Asia::Tehran
            .from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn ytd_follows_calendar_pref() {
        let now = tehran_noon(NaiveDate::from_ymd_opt(2024, 6, 1).unwrap());
        let greg = builder().range(Range::Ytd).window(now).unwrap();
        assert_eq!(greg.start, NaiveDate::from_ymd_opt(2024, 1, 1));
        let jal = builder()
            .range(Range::Ytd)
            .calendar(CalendarPref::Jalali)
            .window(now)
            .unwrap();
        assert_eq!(jal.start, NaiveDate::from_ymd_opt(2024, 3, 20));
        assert_eq!(jal.end, None);
    }

    #[test]
    fn jalali_window_converts_and_validates() {
        let now = Utc::now();
        let w = builder()
            .between_jalali(1403, 1, 1, 1403, 7, 1)
            .window(now)
            .unwrap();
        assert_eq!(w.start, NaiveDate::from_ymd_opt(2024, 3, 20));
        assert_eq!(w.end, NaiveDate::from_ymd_opt(2024, 9, 22));
        assert!(
            builder()
                .between_jalali(1403, 7, 1, 1403, 1, 1)
                .window(now)
                .is_err()
        );
    }

    #[test]
    fn max_range_is_unbounded() {
        let w = builder().range(Range::Max).window(Utc::now()).unwrap();
        assert_eq!((w.start, w.end, w.instants), (None, None, None));
    }

    #[test]
    fn subday_ranges_keep_an_instant_window() {
        let now = tehran_noon(NaiveDate::from_ymd_opt(2024, 6, 1).unwrap());
        for (range, seconds) in [
            (Range::I1m, 60),
            (Range::I2m, 120),
            (Range::I5m, 300),
            (Range::I10m, 600),
            (Range::I15m, 900),
            (Range::I30m, 1_800),
            (Range::I1h, 3_600),
            (Range::I4h, 14_400),
            (Range::I6h, 21_600),
            (Range::I8h, 28_800),
            (Range::I12h, 43_200),
        ] {
            let window = builder().range(range).window(now).unwrap();
            let start = now - chrono::Duration::seconds(seconds);
            assert_eq!(window.instants, Some((start, now)), "{range}");
            assert!(window.start.is_some(), "{range}");
        }
    }

    #[test]
    fn every_interval_variant_is_routed() {
        for interval in [
            Interval::I1s,
            Interval::I2s,
            Interval::I3s,
            Interval::I5s,
            Interval::I6s,
            Interval::I10s,
            Interval::I15s,
            Interval::I30s,
            Interval::I90s,
            Interval::I1m,
            Interval::I2m,
            Interval::I3m,
            Interval::I5m,
            Interval::I6m,
            Interval::I10m,
            Interval::I15m,
            Interval::I30m,
            Interval::I90m,
            Interval::I1h,
            Interval::I2h,
            Interval::I3h,
            Interval::I4h,
            Interval::I6h,
            Interval::I8h,
            Interval::I12h,
            Interval::D1,
            Interval::D5,
            Interval::W1,
            Interval::M1,
            Interval::M3,
            Interval::M6,
            Interval::Y1,
            Interval::Y2,
            Interval::Y5,
            Interval::Y10,
        ] {
            let intraday_width = intraday::bucket_seconds(interval).map(i64::from);
            let daily = interval == Interval::D1;
            let higher = resample::is_higher_timeframe(interval);
            let enabled = [intraday_width.is_some(), daily, higher]
                .into_iter()
                .filter(|flag| *flag)
                .count();
            assert_eq!(enabled, 1, "{interval} must route to exactly one feed");
            assert_eq!(intraday_width, interval.seconds(), "{interval}");
        }
    }

    #[test]
    fn every_range_variant_opens_a_window() {
        let now = tehran_noon(NaiveDate::from_ymd_opt(2024, 6, 1).unwrap());
        for range in [
            Range::I1m,
            Range::I2m,
            Range::I5m,
            Range::I10m,
            Range::I15m,
            Range::I30m,
            Range::I1h,
            Range::I4h,
            Range::I6h,
            Range::I8h,
            Range::I12h,
            Range::D1,
            Range::D5,
            Range::M1,
            Range::M3,
            Range::M6,
            Range::Y1,
            Range::Y2,
            Range::Y5,
            Range::Y10,
            Range::Ytd,
            Range::Max,
        ] {
            let window = builder()
                .range(range)
                .window(now)
                .unwrap_or_else(|err| panic!("{range} is not requestable: {err}"));
            if subday_seconds(range).is_some() {
                assert!(window.instants.is_some(), "{range}");
            } else {
                assert!(window.instants.is_none(), "{range}");
            }
        }
    }

    #[test]
    fn rollup_adjusts_each_session_and_keeps_the_raw_last_close() {
        use adjust::{AdjustEvent, CorporateActions};
        use paft::market::Action;
        use rust_decimal::Decimal;

        let saturday = NaiveDate::from_ymd_opt(2024, 9, 28).unwrap();
        let sunday = NaiveDate::from_ymd_opt(2024, 9, 29).unwrap();
        let session = |day: NaiveDate, open, high, low, close, volume| RawBar {
            day,
            ts: midnight_utc(day),
            open,
            high,
            low,
            close,
            close_unadj: close,
            volume,
        };
        let bars = vec![
            session(saturday, 100.0, 110.0, 90.0, 100.0, 10.0),
            session(sunday, 40.0, 50.0, 30.0, 40.0, 5.0),
        ];
        let corporate = CorporateActions {
            ratios: vec![AdjustEvent {
                ex_date: sunday,
                factor: 0.5,
            }],
            dividends: vec![(saturday, 1.0), (sunday, 2.0)],
            splits: vec![(saturday, 2.0), (sunday, 1.5)],
        };
        let days = [saturday, sunday];
        let divs = on_next_bar(&days, &corporate.dividends);
        let splits = on_next_bar(&days, &corporate.splits);
        let window = Window {
            start: None,
            end: None,
            instants: None,
        };
        let price = |amount: &paft::money::PriceAmount| *amount.as_decimal();

        let adjusted = assemble_higher(
            &bars,
            &corporate,
            &divs,
            &splits,
            &builder().interval(Interval::W1),
            window,
            DisplayCurrency::Irr,
        )
        .unwrap();
        assert_eq!(adjusted.candles.len(), 1);
        let candle = &adjusted.candles[0];
        assert_eq!(candle.ts, midnight_utc(saturday));
        assert_eq!(price(&candle.ohlc.open), Decimal::from(50));
        assert_eq!(price(&candle.ohlc.high), Decimal::from(55));
        assert_eq!(price(&candle.ohlc.low), Decimal::from(30));
        assert_eq!(price(&candle.ohlc.close), Decimal::from(40));
        assert_eq!(
            candle
                .close_unadj
                .as_ref()
                .map(|amount| *amount.as_decimal()),
            Some(Decimal::from(40))
        );
        assert_eq!(
            candle.volume.as_ref().map(|qty| *qty.as_decimal()),
            Some(Decimal::from(15))
        );
        match adjusted.actions.as_slice() {
            [
                Action::Dividend { date, amount },
                Action::Split {
                    date: split_date,
                    numerator,
                    denominator,
                },
            ] => {
                assert_eq!(*date, saturday);
                assert_eq!(amount.amount(), Decimal::from(3));
                assert_eq!(*split_date, saturday);
                assert_eq!((numerator.get(), denominator.get()), (3, 1));
            }
            other => panic!("expected summed dividend and compounded split, got {other:?}"),
        }

        let raw = assemble_higher(
            &bars,
            &corporate,
            &divs,
            &splits,
            &builder().interval(Interval::W1).auto_adjust(false),
            window,
            DisplayCurrency::Irr,
        )
        .unwrap();
        let raw_candle = &raw.candles[0];
        assert_eq!(price(&raw_candle.ohlc.open), Decimal::from(100));
        assert_eq!(price(&raw_candle.ohlc.close), Decimal::from(40));
        assert_eq!(
            raw_candle
                .close_unadj
                .as_ref()
                .map(|amount| *amount.as_decimal()),
            Some(Decimal::from(40))
        );
    }

    #[test]
    fn currency_override_beats_client_default() {
        let irt = DisplayCurrency::Irt.to_currency().unwrap();
        assert_eq!(builder().display_currency().unwrap(), DisplayCurrency::Irr);
        assert_eq!(
            builder().currency(irt).display_currency().unwrap(),
            DisplayCurrency::Irt
        );
        let usd = crate::core::currency_from_code("USD").unwrap();
        assert!(builder().currency(usd).display_currency().is_err());
    }
}
