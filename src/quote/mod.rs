//! Quotes, fast info and instrument info (`yfinance_ir.Ticker.info`).
//!
//! These are Iranian-market types rather than Yahoo's `KeyStatistics` shapes: field names
//! follow the Python `info` keys. Monetary fields are [`Decimal`] amounts in the
//! record's [`currency`](Info::currency) (`IRR` or `IRT`, from the display preference);
//! index and CPI levels are points and carry `currency: None`. A field the provider did
//! not publish is `None`.

use chrono::{NaiveDate, NaiveTime};
use paft::money::Currency;
use rust_decimal::Decimal;

use futures::stream::{self, StreamExt};

use crate::core::prefs::DisplayCurrency;
use crate::core::{
    CallOptions, DiagnosticsRecorder, ProjectionIssue, YfClient, YfError, YfResponse, YfWarning,
    currency_from_code, decimal_from_f64, decimal_from_rial, deven_to_date, u64_from_f64,
    with_call_options,
};
use crate::download::DownloadConcurrency;
use crate::providers::tsetmc::wire::{ClosingPriceInfo, IndexB1Row};
use crate::providers::{crypto, sci, tgju, tsetmc};
use crate::resolve::{DataSource, InstrumentKind, ResolvedInstrument, resolve};

/// Trading state derived from TSETMC `instrumentState.cEtaval`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MarketState {
    /// Allowed to trade (`cEtaval` `A` or empty).
    Regular,
    /// Any other state (suspended, frozen, ...).
    Halted,
}

/// Latest session snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Quote {
    /// Normalized symbol (or CPI alias / index name).
    pub symbol: String,
    /// Long name when known.
    pub long_name: Option<String>,
    /// Provider instrument code.
    pub ins_code: String,
    /// Instrument classification.
    pub kind: InstrumentKind,
    /// Currency of monetary fields; `None` for indices and CPI.
    pub currency: Option<Currency>,
    /// Last traded price (`pDrCotVal`) or latest index / CPI level.
    pub regular_market_price: Option<Decimal>,
    /// Official closing price (`pClosing`, volume-weighted).
    pub close: Option<Decimal>,
    /// Previous session close (`priceYesterday`).
    pub previous_close: Option<Decimal>,
    /// Session open (`priceFirst`).
    pub open: Option<Decimal>,
    /// Session high.
    pub day_high: Option<Decimal>,
    /// Session low.
    pub day_low: Option<Decimal>,
    /// Change vs. previous close.
    pub change: Option<Decimal>,
    /// Percent change vs. previous close.
    pub change_percent: Option<Decimal>,
    /// Shares traded (`qTotTran5J`).
    pub volume: Option<u64>,
    /// Number of trades (`zTotTran`).
    pub trade_count: Option<u64>,
    /// Traded value (`qTotCap`).
    pub trade_value: Option<Decimal>,
    /// Trading state.
    pub market_state: Option<MarketState>,
    /// Session date of the snapshot (Gregorian).
    pub last_trade_date: Option<NaiveDate>,
    /// Tehran wall-clock time of the last update.
    pub last_trade_time: Option<NaiveTime>,
}

/// Lightweight subset of [`Info`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FastInfo {
    /// Normalized symbol.
    pub symbol: String,
    /// Currency of monetary fields; `None` for indices and CPI.
    pub currency: Option<Currency>,
    /// Last price / level.
    pub last_price: Option<Decimal>,
    /// Previous close.
    pub previous_close: Option<Decimal>,
    /// Session open.
    pub open: Option<Decimal>,
    /// Session high.
    pub day_high: Option<Decimal>,
    /// Session low.
    pub day_low: Option<Decimal>,
    /// Shares traded in the session.
    pub last_volume: Option<u64>,
    /// Shares outstanding.
    pub shares: Option<u64>,
    /// Market capitalization (close × shares).
    pub market_cap: Option<Decimal>,
    /// 52-week high.
    pub year_high: Option<Decimal>,
    /// 52-week low.
    pub year_low: Option<Decimal>,
}

/// Instrument info with the Python `info` keys for equities, funds, indices and CPI.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Info {
    /// Normalized symbol.
    pub symbol: String,
    /// Short name (symbol).
    pub short_name: Option<String>,
    /// Long name.
    pub long_name: Option<String>,
    /// ISIN.
    pub isin: Option<String>,
    /// TSETMC `InsCode` (or CPI alias).
    pub ins_code: Option<String>,
    /// Instrument classification (`quoteType`).
    pub quote_type: InstrumentKind,
    /// Exchange / provider label.
    pub exchange: Option<String>,
    /// Market board title.
    pub market: Option<String>,
    /// Sector name.
    pub sector: Option<String>,
    /// Sub-sector (industry) name.
    pub industry: Option<String>,
    /// Currency of monetary fields; `None` for indices and CPI.
    pub currency: Option<Currency>,
    /// Shares outstanding (`zTitad`).
    pub shares_outstanding: Option<u64>,
    /// Estimated (or reported) EPS.
    pub trailing_eps: Option<Decimal>,
    /// Sector P/E.
    pub sector_pe: Option<Decimal>,
    /// Last price ÷ EPS (when EPS > 0).
    pub trailing_pe: Option<Decimal>,
    /// Base volume (`baseVol`).
    pub base_volume: Option<u64>,
    /// Last traded price / level.
    pub regular_market_price: Option<Decimal>,
    /// Previous close (`regularMarketPreviousClose` / `previousClose`).
    pub previous_close: Option<Decimal>,
    /// Session open.
    pub open: Option<Decimal>,
    /// Session high.
    pub day_high: Option<Decimal>,
    /// Session low.
    pub day_low: Option<Decimal>,
    /// Official close (`pClosing`).
    pub close: Option<Decimal>,
    /// Shares traded (`volume` / `regularMarketVolume`).
    pub volume: Option<u64>,
    /// Average daily volume (`qTotTran5JAvg`).
    pub average_volume: Option<Decimal>,
    /// Number of trades.
    pub trade_count: Option<u64>,
    /// Traded value.
    pub trade_value: Option<Decimal>,
    /// Close × shares outstanding.
    pub market_cap: Option<Decimal>,
    /// 52-week low.
    pub fifty_two_week_low: Option<Decimal>,
    /// 52-week high.
    pub fifty_two_week_high: Option<Decimal>,
    /// Trading state.
    pub market_state: Option<MarketState>,
    /// TSETMC `underSupervision` flag (raw value).
    pub under_supervision: Option<i64>,
    /// Last session date.
    pub last_trade_date: Option<NaiveDate>,
    /// Last update time (Tehran clock).
    pub last_trade_time: Option<NaiveTime>,
    /// Index / CPI change vs. previous value.
    pub change: Option<Decimal>,
    /// Index / CPI percent change.
    pub change_percent: Option<Decimal>,
    /// Fund NAV (redemption NAV, as in Python `navPrice`).
    pub nav_price: Option<Decimal>,
    /// Fund redemption NAV (`pRedTran`).
    pub nav_redemption: Option<Decimal>,
    /// Fund subscription NAV (`pSubTran`).
    pub nav_subscription: Option<Decimal>,
    /// NAV publication date.
    pub nav_date: Option<NaiveDate>,
    /// CPI publication frequency (`monthly`).
    pub frequency: Option<String>,
    /// CPI base year.
    pub base_year: Option<i32>,
    /// SCI workbook prefix.
    pub dataset: Option<String>,
    /// CPI month-over-month change, percent.
    pub monthly_inflation: Option<Decimal>,
    /// CPI year-over-year change, percent.
    pub annual_inflation: Option<Decimal>,
    /// Period of the latest CPI observation.
    pub last_period: Option<NaiveDate>,
}

impl Info {
    fn base(instrument: &ResolvedInstrument) -> Self {
        Self {
            symbol: instrument.symbol.clone(),
            short_name: Some(instrument.symbol.clone()),
            long_name: non_empty(&instrument.name),
            isin: None,
            ins_code: Some(instrument.ins_code.clone()),
            quote_type: instrument.kind,
            exchange: None,
            market: None,
            sector: None,
            industry: None,
            currency: None,
            shares_outstanding: None,
            trailing_eps: None,
            sector_pe: None,
            trailing_pe: None,
            base_volume: None,
            regular_market_price: None,
            previous_close: None,
            open: None,
            day_high: None,
            day_low: None,
            close: None,
            volume: None,
            average_volume: None,
            trade_count: None,
            trade_value: None,
            market_cap: None,
            fifty_two_week_low: None,
            fifty_two_week_high: None,
            market_state: None,
            under_supervision: None,
            last_trade_date: None,
            last_trade_time: None,
            change: None,
            change_percent: None,
            nav_price: None,
            nav_redemption: None,
            nav_subscription: None,
            nav_date: None,
            frequency: None,
            base_year: None,
            dataset: None,
            monthly_inflation: None,
            annual_inflation: None,
            last_period: None,
        }
    }

    /// Project the fast-info subset.
    #[must_use]
    pub fn to_fast_info(&self) -> FastInfo {
        FastInfo {
            symbol: self.symbol.clone(),
            currency: self.currency.clone(),
            last_price: self.regular_market_price,
            previous_close: self.previous_close,
            open: self.open,
            day_high: self.day_high,
            day_low: self.day_low,
            last_volume: self.volume,
            shares: self.shares_outstanding,
            market_cap: self.market_cap,
            year_high: self.fifty_two_week_high,
            year_low: self.fifty_two_week_low,
        }
    }
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn rial(v: Option<f64>, display: DisplayCurrency) -> Option<Decimal> {
    v.and_then(|x| decimal_from_rial(x, display))
}

fn scale_rial(amount: Decimal, display: DisplayCurrency) -> Decimal {
    match display {
        DisplayCurrency::Irr => amount,
        DisplayCurrency::Irt => amount / Decimal::TEN,
    }
}

fn dec(v: Option<f64>) -> Option<Decimal> {
    v.and_then(decimal_from_f64)
}

fn count(v: Option<f64>) -> Option<u64> {
    v.and_then(u64_from_f64)
}

fn h_even_time(h: Option<i64>) -> Option<NaiveTime> {
    let h = u32::try_from(h?).ok()?;
    NaiveTime::from_hms_opt(h / 10_000, h / 100 % 100, h % 100)
}

fn market_state(info: &ClosingPriceInfo) -> MarketState {
    let state = info
        .instrument_state
        .as_ref()
        .and_then(|s| s.c_etaval.as_deref())
        .unwrap_or("")
        .trim();
    if state.is_empty() || state == "A" {
        MarketState::Regular
    } else {
        MarketState::Halted
    }
}

fn change_pair(
    last: Option<Decimal>,
    previous: Option<Decimal>,
) -> (Option<Decimal>, Option<Decimal>) {
    match (last, previous) {
        (Some(l), Some(p)) => {
            let change = l - p;
            let pct = (!p.is_zero()).then(|| change / p * Decimal::ONE_HUNDRED);
            (Some(change), pct)
        }
        _ => (None, None),
    }
}

fn is_tsetmc_security(instrument: &ResolvedInstrument) -> bool {
    instrument.source == DataSource::Tsetmc && instrument.kind != InstrumentKind::Index
}

async fn index_row(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<IndexB1Row, YfError> {
    let preferred = u8::try_from(instrument.flow)
        .ok()
        .filter(|f| *f > 0)
        .unwrap_or(1);
    for flow in [preferred, 1, 2] {
        let rows = match tsetmc::indices_all(client, flow).await {
            Ok(rows) => rows,
            Err(
                YfError::MissingData(_)
                | YfError::NotFound(_)
                | YfError::ServerError { .. }
                | YfError::Status { .. },
            ) => continue,
            Err(err) => return Err(err),
        };
        let found = rows.into_iter().find(|r| match &r.ins_code {
            Some(serde_json::Value::String(s)) => s.trim() == instrument.ins_code,
            Some(serde_json::Value::Number(n)) => n.to_string() == instrument.ins_code,
            _ => false,
        });
        if let Some(row) = found {
            return Ok(row);
        }
    }
    Ok(IndexB1Row::default())
}

fn empty_quote(instrument: &ResolvedInstrument) -> Quote {
    Quote {
        symbol: instrument.symbol.clone(),
        long_name: non_empty(&instrument.name),
        ins_code: instrument.ins_code.clone(),
        kind: instrument.kind,
        currency: None,
        regular_market_price: None,
        close: None,
        previous_close: None,
        open: None,
        day_high: None,
        day_low: None,
        change: None,
        change_percent: None,
        volume: None,
        trade_count: None,
        trade_value: None,
        market_state: None,
        last_trade_date: None,
        last_trade_time: None,
    }
}

pub(crate) async fn fetch_quote(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Quote, YfError> {
    if is_tsetmc_security(instrument) {
        return tsetmc_security_quote(client, instrument, display).await;
    }
    match instrument.source {
        DataSource::Tsetmc => index_quote(client, instrument).await,
        DataSource::Sci => sci_quote(client, instrument).await,
        DataSource::Tgju => tgju_quote(client, instrument, display).await,
        DataSource::Crypto => crypto_quote(client, instrument, display).await,
        other if other.is_world() => crate::providers::world::fetch_quote(client, instrument).await,
        other => Err(YfError::Unsupported(format!(
            "quotes are not available for {other:?}"
        ))),
    }
}

async fn tsetmc_security_quote(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Quote, YfError> {
    let mut quote = empty_quote(instrument);
    let cp = tsetmc::closing_price_info(client, &instrument.ins_code).await?;
    quote.currency = Some(display.to_currency()?);
    quote.regular_market_price = rial(cp.p_dr_cot_val, display);
    quote.close = rial(cp.p_closing, display);
    quote.previous_close = rial(cp.price_yesterday, display);
    quote.open = rial(cp.price_first, display);
    quote.day_high = rial(cp.price_max, display);
    quote.day_low = rial(cp.price_min, display);
    (quote.change, quote.change_percent) =
        change_pair(quote.regular_market_price, quote.previous_close);
    quote.volume = count(cp.q_tot_tran5_j);
    quote.trade_count = count(cp.z_tot_tran);
    quote.trade_value = rial(cp.q_tot_cap, display);
    quote.market_state = Some(market_state(&cp));
    quote.last_trade_date = cp
        .d_even
        .filter(|d| *d > 0)
        .map(deven_to_date)
        .transpose()?;
    quote.last_trade_time = h_even_time(cp.h_even);
    Ok(quote)
}

async fn index_quote(client: &YfClient, instrument: &ResolvedInstrument) -> Result<Quote, YfError> {
    let mut quote = empty_quote(instrument);
    let row = index_row(client, instrument).await?;
    quote.regular_market_price = dec(row.x_dr_niv_j_idx004);
    quote.day_high = dec(row.x_ph_niv_j_idx004);
    quote.day_low = dec(row.x_pb_niv_j_idx004);
    quote.change = dec(row.index_change);
    quote.change_percent = dec(row.x_var_idx_j_rf_v);
    Ok(quote)
}

async fn sci_quote(client: &YfClient, instrument: &ResolvedInstrument) -> Result<Quote, YfError> {
    let mut quote = empty_quote(instrument);
    let series = sci::series(client, &instrument.ins_code).await?;
    let n = series.observations.len();
    let level = |i: usize| {
        series
            .observations
            .get(i)
            .and_then(|(_, v)| decimal_from_f64(*v))
    };
    quote.regular_market_price = n.checked_sub(1).and_then(level);
    quote.previous_close = n.checked_sub(2).and_then(level);
    (quote.change, quote.change_percent) =
        change_pair(quote.regular_market_price, quote.previous_close);
    quote.last_trade_date = series.observations.last().map(|(d, _)| *d);
    Ok(quote)
}

async fn tgju_quote(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Quote, YfError> {
    let mut quote = empty_quote(instrument);
    let rows = tgju::history(client, &instrument.ins_code).await?;
    quote.currency = Some(display.to_currency()?);
    let last = rows.last();
    let prev = rows.len().checked_sub(2).and_then(|i| rows.get(i));
    quote.regular_market_price = last.and_then(|b| rial(Some(b.close), display));
    quote.close = quote.regular_market_price;
    quote.open = last.and_then(|b| rial(Some(b.open), display));
    quote.day_high = last.and_then(|b| rial(Some(b.high), display));
    quote.day_low = last.and_then(|b| rial(Some(b.low), display));
    quote.previous_close = prev.and_then(|b| rial(Some(b.close), display));
    (quote.change, quote.change_percent) =
        change_pair(quote.regular_market_price, quote.previous_close);
    quote.last_trade_date = last.map(|b| b.day);
    Ok(quote)
}

async fn crypto_quote(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Quote, YfError> {
    let mut quote = empty_quote(instrument);
    let snap = crypto::ticker(client, &instrument.ins_code).await?;
    let pair = crypto::Pair::parse(&instrument.ins_code).ok_or_else(|| {
        YfError::InvalidParams(format!("bad crypto pair: {}", instrument.ins_code))
    })?;
    let money = |v: Option<f64>| {
        v.and_then(|x| {
            if pair.is_rial_quote() {
                decimal_from_rial(crypto::to_rial(x, snap.price_unit), display)
            } else {
                decimal_from_f64(x)
            }
        })
    };
    quote.currency = Some(if pair.is_rial_quote() {
        display.to_currency()?
    } else {
        currency_from_code(&pair.quote)?
    });
    quote.regular_market_price = money(snap.last);
    quote.previous_close = money(snap.previous_close);
    quote.open = money(snap.open);
    quote.day_high = money(snap.high);
    quote.day_low = money(snap.low);
    (quote.change, quote.change_percent) =
        change_pair(quote.regular_market_price, quote.previous_close);
    quote.volume = snap.base_volume.and_then(u64_from_f64);
    Ok(quote)
}

pub(crate) async fn fetch_info(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Info, YfError> {
    if is_tsetmc_security(instrument) {
        return equity_info(client, instrument, display).await;
    }
    match instrument.source {
        DataSource::Tsetmc => {
            let row = index_row(client, instrument).await?;
            let mut info = Info::base(instrument);
            info.exchange = Some("TSETMC".into());
            info.regular_market_price = dec(row.x_dr_niv_j_idx004);
            info.day_high = dec(row.x_ph_niv_j_idx004);
            info.day_low = dec(row.x_pb_niv_j_idx004);
            info.change_percent = dec(row.x_var_idx_j_rf_v);
            info.change = dec(row.index_change);
            Ok(info)
        }
        DataSource::Sci => cpi_info(client, instrument).await,
        DataSource::Tgju => {
            let quote = fetch_quote(client, instrument, display).await?;
            let mut info = Info::base(instrument);
            info.exchange = Some("TGJU".into());
            info.currency = quote.currency;
            info.regular_market_price = quote.regular_market_price;
            info.previous_close = quote.previous_close;
            info.open = quote.open;
            info.day_high = quote.day_high;
            info.day_low = quote.day_low;
            info.close = quote.close;
            info.change = quote.change;
            info.change_percent = quote.change_percent;
            info.last_trade_date = quote.last_trade_date;
            Ok(info)
        }
        DataSource::Crypto => {
            let quote = fetch_quote(client, instrument, display).await?;
            let mut info = Info::base(instrument);
            info.exchange = Some(client.crypto_exchange().id().into());
            info.currency = quote.currency;
            info.regular_market_price = quote.regular_market_price;
            info.previous_close = quote.previous_close;
            info.open = quote.open;
            info.day_high = quote.day_high;
            info.day_low = quote.day_low;
            info.volume = quote.volume;
            info.change = quote.change;
            info.change_percent = quote.change_percent;
            Ok(info)
        }
        other if other.is_world() => {
            let quote = crate::providers::world::fetch_quote(client, instrument).await?;
            let mut info = Info::base(instrument);
            info.exchange = Some(other.label().into());
            info.currency = quote.currency;
            info.regular_market_price = quote.regular_market_price;
            info.previous_close = quote.previous_close;
            info.open = quote.open;
            info.day_high = quote.day_high;
            info.day_low = quote.day_low;
            info.close = quote.close;
            info.volume = quote.volume;
            info.change = quote.change;
            info.change_percent = quote.change_percent;
            info.last_trade_date = quote.last_trade_date;
            Ok(info)
        }
        other => Err(YfError::Unsupported(format!(
            "info is not available for {other:?}"
        ))),
    }
}

async fn equity_info(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Info, YfError> {
    let raw = tsetmc::instrument_info(client, &instrument.ins_code).await?;
    let cp = tsetmc::closing_price_info(client, &instrument.ins_code).await?;
    let identity = tsetmc::identity(client, &instrument.ins_code).await?;

    let eps_block = raw.eps.clone().unwrap_or_default();
    let eps_raw = eps_block
        .estimated_eps
        .filter(|v| *v != 0.0)
        .or(eps_block.eps_value);
    let shares = raw.z_titad;
    let close = cp.p_closing;
    let last = cp.p_dr_cot_val;

    let mut info = Info::base(instrument);
    info.long_name =
        non_empty(&instrument.name).or_else(|| raw.l_val30.as_deref().and_then(non_empty));
    info.isin.clone_from(&instrument.isin);
    info.exchange = raw
        .flow_title
        .as_deref()
        .and_then(non_empty)
        .or_else(|| identity.flow_title.as_deref().and_then(non_empty))
        .or_else(|| Some("TSETMC".into()));
    info.market = non_empty(&instrument.market)
        .or_else(|| identity.cgr_val_cot_title.as_deref().and_then(non_empty));
    info.sector = raw
        .sector
        .as_ref()
        .or(identity.sector.as_ref())
        .and_then(|s| s.l_sec_val.as_deref())
        .and_then(non_empty);
    info.industry = identity
        .sub_sector
        .as_ref()
        .and_then(|s| s.l_so_sec_val.as_deref())
        .and_then(non_empty);
    info.currency = Some(display.to_currency()?);
    info.shares_outstanding = count(shares);
    info.trailing_eps = rial(eps_raw, display);
    info.sector_pe = dec(eps_block.sector_pe);
    info.trailing_pe = match (dec(last), dec(eps_raw)) {
        (Some(l), Some(e)) if e > Decimal::ZERO && !l.is_zero() => Some(l / e),
        _ => None,
    };
    info.base_volume = count(raw.base_vol);
    info.regular_market_price = rial(last, display);
    info.previous_close = rial(cp.price_yesterday, display);
    info.open = rial(cp.price_first, display);
    info.day_high = rial(cp.price_max, display);
    info.day_low = rial(cp.price_min, display);
    info.close = rial(close, display);
    info.volume = count(cp.q_tot_tran5_j);
    info.average_volume = dec(raw.q_tot_tran5_j_avg);
    info.trade_count = count(cp.z_tot_tran);
    info.trade_value = rial(cp.q_tot_cap, display);
    info.market_cap = match (dec(close), dec(shares)) {
        (Some(c), Some(s)) if !c.is_zero() && !s.is_zero() => {
            c.checked_mul(s).map(|cap| scale_rial(cap, display))
        }
        _ => None,
    };
    info.fifty_two_week_low = rial(raw.min_year, display);
    info.fifty_two_week_high = rial(raw.max_year, display);
    info.market_state = Some(market_state(&cp));
    info.under_supervision = raw.under_supervision;
    info.last_trade_date = cp
        .d_even
        .filter(|d| *d > 0)
        .map(deven_to_date)
        .transpose()?;
    info.last_trade_time = h_even_time(cp.h_even);

    if instrument.kind == InstrumentKind::Etf {
        match tsetmc::etf(client, &instrument.ins_code).await {
            Ok(fund) => {
                info.nav_price = rial(fund.p_red_tran, display);
                info.nav_redemption = rial(fund.p_red_tran, display);
                info.nav_subscription = rial(fund.p_sub_tran, display);
                info.nav_date = fund
                    .deven
                    .filter(|d| *d > 0)
                    .map(deven_to_date)
                    .transpose()?;
            }
            Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(info)
}

fn pct_change(last: Decimal, base: Decimal) -> Option<Decimal> {
    (!base.is_zero()).then(|| (last / base - Decimal::ONE) * Decimal::ONE_HUNDRED)
}

async fn cpi_info(client: &YfClient, instrument: &ResolvedInstrument) -> Result<Info, YfError> {
    let series = sci::series(client, &instrument.ins_code).await?;
    let levels: Vec<Decimal> = series
        .observations
        .iter()
        .filter_map(|(_, v)| decimal_from_f64(*v))
        .collect();
    let n = levels.len();
    let last = n.checked_sub(1).map(|i| levels[i]);
    let prev = n.checked_sub(2).map(|i| levels[i]);
    let year_ago = n.checked_sub(13).map(|i| levels[i]);

    let mut info = Info::base(instrument);
    info.long_name = non_empty(&series.title).or_else(|| Some(instrument.symbol.clone()));
    info.exchange = Some("SCI".into());
    info.frequency = Some("monthly".into());
    info.base_year = series.base_year;
    info.dataset = Some(series.dataset.clone());
    info.regular_market_price = last;
    info.previous_close = prev;
    info.monthly_inflation = last.zip(prev).and_then(|(l, p)| pct_change(l, p));
    info.annual_inflation = last.zip(year_ago).and_then(|(l, y)| pct_change(l, y));
    info.last_period = series.observations.last().map(|(d, _)| *d);
    Ok(info)
}

/// Concurrently fetch quotes for many symbols.
///
/// # Errors
/// Returns [`YfError::InvalidParams`] when no symbols were given, or
/// [`YfError::DataQuality`] in strict mode when a symbol fails.
pub async fn quotes<I, S>(client: &YfClient, symbols: I) -> Result<Vec<Quote>, YfError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    QuotesBuilder::new(client).symbols(symbols).fetch().await
}

/// Builder for multi-symbol quote fetches.
#[derive(Debug, Clone)]
pub struct QuotesBuilder {
    client: YfClient,
    symbols: Vec<String>,
    concurrency: DownloadConcurrency,
    options: CallOptions,
}

impl QuotesBuilder {
    /// Create an empty quotes builder.
    #[must_use]
    pub fn new(client: &YfClient) -> Self {
        Self {
            client: client.clone(),
            symbols: Vec::new(),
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

    /// Maximum concurrent symbol requests (default 4).
    #[must_use]
    pub const fn concurrency(mut self, concurrency: DownloadConcurrency) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Fetch quotes; failed symbols are omitted in best-effort mode.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] when no symbols were given, or
    /// [`YfError::DataQuality`] in strict mode when a symbol fails.
    pub async fn fetch(&self) -> Result<Vec<Quote>, YfError> {
        Ok(self.fetch_with_diagnostics().await?.into_data())
    }

    /// Fetch quotes and return per-symbol failures as diagnostics.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] when no symbols were given, or
    /// [`YfError::DataQuality`] in strict mode when a symbol fails.
    pub async fn fetch_with_diagnostics(&self) -> Result<YfResponse<Vec<Quote>>, YfError> {
        with_call_options(self.options.clone(), || async {
            let mut symbols: Vec<String> = Vec::new();
            for sym in &self.symbols {
                let trimmed = sym.trim();
                if !trimmed.is_empty() && !symbols.iter().any(|s| s == trimmed) {
                    symbols.push(trimmed.to_owned());
                }
            }
            if symbols.is_empty() {
                return Err(YfError::InvalidParams("no symbols specified".into()));
            }

            let display = self.client.display_currency();
            let mut results: Vec<(usize, String, Result<Quote, YfError>)> =
                stream::iter(symbols.into_iter().enumerate())
                    .map(|(index, symbol)| {
                        let client = self.client.clone();
                        async move {
                            let result = async {
                                let instrument = resolve(&client, &symbol).await?;
                                fetch_quote(&client, &instrument, display).await
                            }
                            .await;
                            (index, symbol, result)
                        }
                    })
                    .buffer_unordered(self.concurrency.get())
                    .collect()
                    .await;
            results.sort_unstable_by_key(|(index, _, _)| *index);

            let mut recorder = DiagnosticsRecorder::new(self.options.data_quality());
            let mut quotes = Vec::new();
            for (_, symbol, result) in results {
                match result {
                    Ok(quote) => quotes.push(quote),
                    Err(error) => {
                        recorder.record(YfWarning::SuppressedError {
                            endpoint: "quotes",
                            operation: "quote",
                            error: format!("{symbol}: {error}"),
                        })?;
                        recorder.record(YfWarning::DroppedItem {
                            endpoint: "quotes",
                            item: "symbol",
                            key: Some(symbol),
                            reason: ProjectionIssue::ProviderError {
                                message: error.to_string(),
                            },
                        })?;
                    }
                }
            }
            Ok(recorder.finish(quotes))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h_even_parses_hhmmss() {
        assert_eq!(
            h_even_time(Some(123_000)),
            NaiveTime::from_hms_opt(12, 30, 0)
        );
        assert_eq!(h_even_time(Some(-1)), None);
    }

    #[test]
    fn change_pair_handles_zero_previous() {
        let (c, p) = change_pair(Some(Decimal::from(110)), Some(Decimal::from(100)));
        assert_eq!(c, Some(Decimal::from(10)));
        assert_eq!(p, Some(Decimal::from(10)));
        let (_, p) = change_pair(Some(Decimal::from(1)), Some(Decimal::ZERO));
        assert_eq!(p, None);
    }

    #[test]
    fn pct_change_is_percent() {
        assert_eq!(
            pct_change(Decimal::from(121), Decimal::from(100)),
            Some(Decimal::from(21))
        );
    }
}
