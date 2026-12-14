//! Historical OHLCV builders for Iranian instruments.

mod adjust;

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::{
    AdjustmentAnchor, Candle, CorporateActionAdjustmentCauses, HistoryMeta, HistoryResponse, Ohlc,
    OhlcPriceBasis, PriceBasis,
};

use crate::core::{YfClient, YfError, irr, price_amount_from_f64, quantity_from_f64};
use crate::providers::tsetmc;
use crate::resolve::{InstrumentKind, ResolvedInstrument, resolve};

use adjust::{actions_to_paft, adjust_factors, corporate_events, deven_to_date, on_next_bar};

/// Fluent builder for a single-symbol history request.
#[derive(Debug, Clone)]
pub struct HistoryBuilder {
    client: YfClient,
    symbol: String,
    range: Option<Range>,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    interval: Interval,
    auto_adjust: bool,
    include_actions: bool,
}

impl HistoryBuilder {
    /// Create a history builder for `symbol`.
    #[must_use]
    pub fn new(client: &YfClient, symbol: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            symbol: symbol.into(),
            range: Some(Range::M6),
            start: None,
            end: None,
            interval: Interval::D1,
            auto_adjust: true,
            include_actions: true,
        }
    }

    /// Select a relative lookback range (clears absolute `between` bounds).
    #[must_use]
    pub const fn range(mut self, range: Range) -> Self {
        self.range = Some(range);
        self.start = None;
        self.end = None;
        self
    }

    /// Select an absolute `[start, end)` window in UTC (clears relative range).
    #[must_use]
    pub const fn between(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        self.start = Some(start);
        self.end = Some(end);
        self.range = None;
        self
    }

    /// Bar interval. Only [`Interval::D1`] is implemented in this slice.
    #[must_use]
    pub const fn interval(mut self, interval: Interval) -> Self {
        self.interval = interval;
        self
    }

    /// When true, OHLC prices are reverse-adjusted for corporate actions.
    #[must_use]
    pub const fn auto_adjust(mut self, yes: bool) -> Self {
        self.auto_adjust = yes;
        self
    }

    /// When true, dividends and splits are included in [`HistoryResponse::actions`].
    #[must_use]
    pub const fn actions(mut self, yes: bool) -> Self {
        self.include_actions = yes;
        self
    }

    /// Fetch candles only.
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures.
    pub async fn fetch(&self) -> Result<Vec<Candle>, YfError> {
        Ok(self.fetch_full().await?.candles)
    }

    /// Fetch candles, actions, and metadata.
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures.
    pub async fn fetch_full(&self) -> Result<HistoryResponse, YfError> {
        if self.interval != Interval::D1 {
            return Err(YfError::Unsupported(format!(
                "interval {:?} is not implemented yet (daily TSETMC only in this slice)",
                self.interval
            )));
        }

        let instrument = resolve(&self.client, &self.symbol).await?;
        if !instrument.is_tsetmc() {
            return Err(YfError::Unsupported(format!(
                "history for {:?} is not implemented in this crate slice",
                instrument.source
            )));
        }
        if instrument.kind == InstrumentKind::Index {
            return Err(YfError::Unsupported(
                "index history is not implemented in this crate slice".into(),
            ));
        }

        fetch_tsetmc_daily(&self.client, &instrument, self).await
    }
}

#[allow(clippy::too_many_lines)]
async fn fetch_tsetmc_daily(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    req: &HistoryBuilder,
) -> Result<HistoryResponse, YfError> {
    let mut codes = instrument.alt_ins_codes.clone();
    codes.push(instrument.ins_code.clone());

    let mut bars = Vec::new();
    for code in &codes {
        match tsetmc::closing_price_daily_list(client, code, 0).await {
            Ok(rows) => bars.extend(rows),
            Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {}
            Err(err) => return Err(err),
        }
    }
    if bars.is_empty() {
        return Ok(empty_response());
    }

    // Primary InsCode is appended last so it wins on overlapping dates.
    let mut by_date = BTreeMap::new();
    for bar in bars {
        by_date.insert(bar.d_even, bar);
    }
    let bars: Vec<_> = by_date.into_values().collect();

    let mut dates = Vec::new();
    let mut opens = Vec::new();
    let mut highs = Vec::new();
    let mut lows = Vec::new();
    let mut closes = Vec::new();
    let mut volumes = Vec::new();

    for bar in &bars {
        let volume = bar.q_tot_tran5_j.unwrap_or(0.0);
        let count = bar.z_tot_tran.unwrap_or(0.0);
        if volume == 0.0 && count == 0.0 {
            continue;
        }
        let date = deven_to_date(bar.d_even)?;
        dates.push(date);
        opens.push(bar.price_first.unwrap_or(0.0));
        highs.push(bar.price_max.unwrap_or(0.0));
        lows.push(bar.price_min.unwrap_or(0.0));
        closes.push(bar.p_closing.unwrap_or(0.0));
        volumes.push(volume);
    }

    let corporate = corporate_events(client, instrument).await?;
    let factors = adjust_factors(&dates, &corporate.ratios);
    let div_on_bars = on_next_bar(&dates, &corporate.dividends);
    let split_on_bars = on_next_bar(&dates, &corporate.splits);

    let (start_date, end_date) = window_bounds(req)?;

    let currency = irr()?;
    let mut candles = Vec::new();
    let mut kept_dates = Vec::new();
    let mut kept_divs = Vec::new();
    let mut kept_splits = Vec::new();

    for i in 0..dates.len() {
        if let Some(start) = start_date
            && dates[i] < start
        {
            continue;
        }
        if let Some(end) = end_date
            && dates[i] >= end
        {
            continue;
        }

        let factor = factors[i];
        let (open, high, low, close, close_unadj) = if req.auto_adjust {
            (
                opens[i] * factor,
                highs[i] * factor,
                lows[i] * factor,
                closes[i] * factor,
                Some(closes[i]),
            )
        } else {
            (
                opens[i],
                highs[i],
                lows[i],
                closes[i],
                Some(closes[i] * factor),
            )
        };

        let Some(open_p) = price_amount_from_f64(open) else {
            continue;
        };
        let Some(high_p) = price_amount_from_f64(high) else {
            continue;
        };
        let Some(low_p) = price_amount_from_f64(low) else {
            continue;
        };
        let Some(close_p) = price_amount_from_f64(close) else {
            continue;
        };
        let close_unadj_p = close_unadj.and_then(price_amount_from_f64);

        let ts = Utc.from_utc_datetime(&dates[i].and_hms_opt(0, 0, 0).expect("midnight"));

        candles.push(Candle {
            ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(open_p, high_p, low_p, close_p),
            close_unadj: close_unadj_p,
            volume: quantity_from_f64(volumes[i]),
            provider: (),
        });
        kept_dates.push(dates[i]);
        kept_divs.push(div_on_bars[i]);
        kept_splits.push(split_on_bars[i]);
    }

    let actions = if req.include_actions {
        actions_to_paft(&kept_dates, &kept_divs, &kept_splits, &currency)?
    } else {
        Vec::new()
    };

    let price_basis = if req.auto_adjust && !corporate.ratios.is_empty() {
        OhlcPriceBasis::uniform(PriceBasis::CorporateActionAdjusted {
            anchor: AdjustmentAnchor::ProviderLatestBasis,
            causes: CorporateActionAdjustmentCauses::splits()
                .union(CorporateActionAdjustmentCauses::dividends()),
        })
    } else {
        OhlcPriceBasis::raw()
    };

    Ok(HistoryResponse {
        candles,
        actions,
        price_basis,
        meta: Some(HistoryMeta {
            timezone: Some(chrono_tz::Asia::Tehran),
            utc_offset_seconds: Some(3 * 3600 + 30 * 60),
        }),
        provider: (),
    })
}

const fn empty_response() -> HistoryResponse {
    HistoryResponse {
        candles: Vec::new(),
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(HistoryMeta {
            timezone: Some(chrono_tz::Asia::Tehran),
            utc_offset_seconds: Some(3 * 3600 + 30 * 60),
        }),
        provider: (),
    }
}

fn window_bounds(req: &HistoryBuilder) -> Result<(Option<NaiveDate>, Option<NaiveDate>), YfError> {
    if let (Some(start), Some(end)) = (req.start, req.end) {
        if end <= start {
            return Err(YfError::InvalidParams(
                "history end must be after start".into(),
            ));
        }
        return Ok((Some(start.date_naive()), Some(end.date_naive())));
    }
    if let Some(range) = req.range {
        let end = Utc::now().date_naive();
        let start = range_start(range, end)?;
        return Ok((Some(start), Some(end.succ_opt().unwrap_or(end))));
    }
    Ok((None, None))
}

fn range_start(range: Range, end: NaiveDate) -> Result<NaiveDate, YfError> {
    let days = match range {
        Range::D1 => 1,
        Range::D5 => 5,
        Range::M1 => 31,
        Range::M3 => 92,
        Range::M6 => 183,
        Range::Y1 => 366,
        Range::Y2 => 732,
        Range::Y5 => 1827,
        Range::Y10 => 3653,
        Range::Ytd => {
            return Ok(NaiveDate::from_ymd_opt(end.year(), 1, 1).unwrap_or(end));
        }
        Range::Max => {
            return Ok(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap_or(end));
        }
        other => {
            return Err(YfError::Unsupported(format!(
                "range {other:?} is not mapped yet"
            )));
        }
    };
    Ok(end
        .checked_sub_signed(chrono::Duration::days(days))
        .unwrap_or(end))
}
