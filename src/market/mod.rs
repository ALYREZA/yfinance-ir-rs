//! TSETMC market microstructure: order book, client types, holders and options.
//!
//! Ports the matching `yfinance_ir.Ticker` properties. Prices and traded values are
//! [`Decimal`] amounts in the record's `currency` (display preference); share counts,
//! order counts and volumes are integers. Missing provider fields are `None`.

use chrono::{DateTime, NaiveDate, Utc};
use paft::money::Currency;
use rust_decimal::Decimal;

use crate::core::prefs::DisplayCurrency;
use crate::core::{
    YfClient, YfError, date_to_deven, decimal_from_f64, decimal_from_rial, deven_to_date,
    u64_from_f64,
};
use crate::providers::tsetmc::wire::OptionWatchRow;
use crate::providers::{crypto, tsetmc};
use crate::resolve::{DataSource, InstrumentKind, ResolvedInstrument, normalize};
use rust_decimal::prelude::ToPrimitive;

/// One order-book level (`BestLimits`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OrderBookLevel {
    /// 1-based depth level.
    pub level: u32,
    /// Number of bid orders.
    pub bid_count: Option<u64>,
    /// Bid volume (shares).
    pub bid_volume: Option<u64>,
    /// Bid price.
    pub bid_price: Option<Decimal>,
    /// Ask price.
    pub ask_price: Option<Decimal>,
    /// Ask volume (shares).
    pub ask_volume: Option<u64>,
    /// Number of ask orders.
    pub ask_count: Option<u64>,
}

/// Order book snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OrderBook {
    /// Currency of bid/ask prices.
    pub currency: Currency,
    /// Levels, best first.
    pub levels: Vec<OrderBookLevel>,
}

/// Latest session's individual (حقیقی) vs. institutional (حقوقی) breakdown.
///
/// `ClientType/GetClientType` publishes counts and volumes only (no values).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClientTypes {
    /// Session date (`ClosingPriceInfo.dEven`), when known.
    pub date: Option<NaiveDate>,
    /// Individual buyers.
    pub individual_buy_count: Option<u64>,
    /// Institutional buyers.
    pub institutional_buy_count: Option<u64>,
    /// Individual sellers.
    pub individual_sell_count: Option<u64>,
    /// Institutional sellers.
    pub institutional_sell_count: Option<u64>,
    /// Shares bought by individuals.
    pub individual_buy_volume: Option<u64>,
    /// Shares bought by institutions.
    pub institutional_buy_volume: Option<u64>,
    /// Shares sold by individuals.
    pub individual_sell_volume: Option<u64>,
    /// Shares sold by institutions.
    pub institutional_sell_volume: Option<u64>,
}

/// One day of the legacy client-type history feed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClientTypeDay {
    /// Session date.
    pub date: NaiveDate,
    /// Currency of the `*_value` fields.
    pub currency: Currency,
    /// Individual buyers.
    pub individual_buy_count: Option<u64>,
    /// Institutional buyers.
    pub institutional_buy_count: Option<u64>,
    /// Individual sellers.
    pub individual_sell_count: Option<u64>,
    /// Institutional sellers.
    pub institutional_sell_count: Option<u64>,
    /// Shares bought by individuals.
    pub individual_buy_volume: Option<u64>,
    /// Shares bought by institutions.
    pub institutional_buy_volume: Option<u64>,
    /// Shares sold by individuals.
    pub individual_sell_volume: Option<u64>,
    /// Shares sold by institutions.
    pub institutional_sell_volume: Option<u64>,
    /// Value bought by individuals.
    pub individual_buy_value: Option<Decimal>,
    /// Value bought by institutions.
    pub institutional_buy_value: Option<Decimal>,
    /// Value sold by individuals.
    pub individual_sell_value: Option<Decimal>,
    /// Value sold by institutions.
    pub institutional_sell_value: Option<Decimal>,
}

/// One major shareholder (`Shareholder/{ins}/{dEven}`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct MajorHolder {
    /// Holder name.
    pub holder: String,
    /// Shares held.
    pub shares: Option<u64>,
    /// Percent of shares outstanding.
    pub percent: Option<Decimal>,
    /// Change in holding.
    pub change: Option<Decimal>,
}

/// One option contract leg (call or put).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OptionContract {
    /// Contract symbol (`lVal18AFC_C` / `_P`).
    pub contract_symbol: String,
    /// Contract `InsCode`.
    pub ins_code: String,
    /// Expiration date (Gregorian).
    pub expiration: NaiveDate,
    /// Currency of price fields.
    pub currency: Currency,
    /// Strike price.
    pub strike: Option<Decimal>,
    /// Last traded price.
    pub last_price: Option<Decimal>,
    /// Closing price.
    pub close: Option<Decimal>,
    /// Previous close.
    pub previous_close: Option<Decimal>,
    /// Best bid.
    pub bid: Option<Decimal>,
    /// Best ask.
    pub ask: Option<Decimal>,
    /// Best bid size.
    pub bid_size: Option<u64>,
    /// Best ask size.
    pub ask_size: Option<u64>,
    /// Last − previous close.
    pub change: Option<Decimal>,
    /// Percent change vs. previous close.
    pub percent_change: Option<Decimal>,
    /// Contracts traded.
    pub volume: Option<u64>,
    /// Traded value.
    pub value: Option<Decimal>,
    /// Open interest.
    pub open_interest: Option<u64>,
    /// Call: strike < underlying; put: strike > underlying.
    pub in_the_money: bool,
    /// Underlying shares per contract.
    pub contract_size: Option<u64>,
}

/// Underlying snapshot attached to an option chain.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OptionUnderlying {
    /// Underlying symbol.
    pub symbol: String,
    /// Underlying `InsCode`.
    pub ins_code: String,
    /// Currency of price fields.
    pub currency: Currency,
    /// Last traded price.
    pub regular_market_price: Option<Decimal>,
    /// Closing price.
    pub close: Option<Decimal>,
    /// Previous close.
    pub previous_close: Option<Decimal>,
}

/// Calls and puts for one expiration.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OptionChain {
    /// Expiration date.
    pub expiration: NaiveDate,
    /// Calls, ascending strike.
    pub calls: Vec<OptionContract>,
    /// Puts, ascending strike.
    pub puts: Vec<OptionContract>,
    /// Underlying snapshot.
    pub underlying: OptionUnderlying,
}

pub(crate) fn require_tsetmc(instrument: &ResolvedInstrument, what: &str) -> Result<(), YfError> {
    if instrument.is_tsetmc() && instrument.kind != InstrumentKind::Index {
        Ok(())
    } else {
        Err(YfError::Unsupported(format!(
            "{what} is only available for TSETMC securities (not {:?} from {:?})",
            instrument.kind, instrument.source
        )))
    }
}

fn rial(v: Option<f64>, display: DisplayCurrency) -> Option<Decimal> {
    v.and_then(|x| decimal_from_rial(x, display))
}

fn count(v: Option<f64>) -> Option<u64> {
    v.and_then(u64_from_f64)
}

fn count_i(v: Option<i64>) -> Option<u64> {
    v.and_then(|x| u64::try_from(x).ok())
}

async fn last_session(client: &YfClient, ins_code: &str) -> Result<Option<NaiveDate>, YfError> {
    let cp = tsetmc::closing_price_info(client, ins_code).await?;
    cp.d_even.filter(|d| *d > 0).map(deven_to_date).transpose()
}

pub(crate) async fn orderbook(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<OrderBook, YfError> {
    if crate::providers::world::has_orderbook(instrument.source) {
        return crate::providers::world::fetch_orderbook(client, instrument).await;
    }
    if instrument.source == DataSource::Crypto {
        return crypto_orderbook(client, instrument, display).await;
    }
    require_tsetmc(instrument, "orderbook")?;
    let rows = tsetmc::best_limits(client, &instrument.ins_code).await?;
    let levels = rows
        .into_iter()
        .zip(1_u32..)
        .map(|(row, level)| OrderBookLevel {
            level,
            bid_count: count_i(row.z_ord_me_dem),
            bid_volume: count(row.q_tit_me_dem),
            bid_price: rial(row.p_me_dem, display),
            ask_price: rial(row.p_me_of, display),
            ask_volume: count(row.q_tit_me_of),
            ask_count: count_i(row.z_ord_me_of),
        })
        .collect();
    Ok(OrderBook {
        currency: display.to_currency()?,
        levels,
    })
}

async fn crypto_orderbook(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<OrderBook, YfError> {
    let pair = crypto::Pair::parse(&instrument.ins_code).ok_or_else(|| {
        YfError::InvalidParams(format!("bad crypto pair: {}", instrument.ins_code))
    })?;
    let (bids, asks) = crypto::orderbook(client, &instrument.ins_code, 5).await?;
    let depth = bids.len().max(asks.len());
    let currency = if pair.is_rial_quote() {
        display.to_currency()?
    } else {
        crate::core::currency_from_code(&pair.quote)?
    };
    let mut levels = Vec::with_capacity(depth);
    for i in 0..depth {
        let bid = bids.get(i).copied();
        let ask = asks.get(i).copied();
        let bid_price = bid.map(|(p, _)| p).and_then(|p| {
            if pair.is_rial_quote() {
                // Nobitex /v3 quotes Rial; display preference scales from Rial.
                decimal_from_rial(p, display)
            } else {
                decimal_from_f64(p)
            }
        });
        let ask_price = ask.map(|(p, _)| p).and_then(|p| {
            if pair.is_rial_quote() {
                decimal_from_rial(p, display)
            } else {
                decimal_from_f64(p)
            }
        });
        levels.push(OrderBookLevel {
            level: u32::try_from(i + 1).unwrap_or(u32::MAX),
            bid_count: None,
            bid_volume: bid
                .map(|(_, q)| q)
                .and_then(decimal_from_f64)
                .and_then(|d| d.to_u64()),
            bid_price,
            ask_price,
            ask_volume: ask
                .map(|(_, q)| q)
                .and_then(decimal_from_f64)
                .and_then(|d| d.to_u64()),
            ask_count: None,
        });
    }
    Ok(OrderBook { currency, levels })
}

pub(crate) async fn client_types(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<ClientTypes, YfError> {
    require_tsetmc(instrument, "client_types")?;
    let row = tsetmc::client_type(client, &instrument.ins_code).await?;
    Ok(ClientTypes {
        date: last_session(client, &instrument.ins_code).await?,
        individual_buy_count: count(row.buy_count_i),
        institutional_buy_count: count(row.buy_count_n),
        individual_sell_count: count(row.sell_count_i),
        institutional_sell_count: count(row.sell_count_n),
        individual_buy_volume: count(row.buy_i_volume),
        institutional_buy_volume: count(row.buy_n_volume),
        individual_sell_volume: count(row.sell_i_volume),
        institutional_sell_volume: count(row.sell_n_volume),
    })
}

pub(crate) async fn client_type_history(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    display: DisplayCurrency,
) -> Result<Vec<ClientTypeDay>, YfError> {
    require_tsetmc(instrument, "client_type_history")?;
    let currency = display.to_currency()?;
    let rows = tsetmc::client_type_history(client, &instrument.ins_code).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok(date) = deven_to_date(row.d_even) else {
            continue;
        };
        out.push(ClientTypeDay {
            date,
            currency: currency.clone(),
            individual_buy_count: u64_from_f64(row.individual_buy_count),
            institutional_buy_count: u64_from_f64(row.institutional_buy_count),
            individual_sell_count: u64_from_f64(row.individual_sell_count),
            institutional_sell_count: u64_from_f64(row.institutional_sell_count),
            individual_buy_volume: u64_from_f64(row.individual_buy_volume),
            institutional_buy_volume: u64_from_f64(row.institutional_buy_volume),
            individual_sell_volume: u64_from_f64(row.individual_sell_volume),
            institutional_sell_volume: u64_from_f64(row.institutional_sell_volume),
            individual_buy_value: decimal_from_rial(row.individual_buy_value, display),
            institutional_buy_value: decimal_from_rial(row.institutional_buy_value, display),
            individual_sell_value: decimal_from_rial(row.individual_sell_value, display),
            institutional_sell_value: decimal_from_rial(row.institutional_sell_value, display),
        });
    }
    Ok(out)
}

pub(crate) async fn major_holders(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Vec<MajorHolder>, YfError> {
    require_tsetmc(instrument, "major_holders")?;
    let deven = last_session(client, &instrument.ins_code)
        .await?
        .map_or(0, date_to_deven);
    let rows = tsetmc::shareholders(client, &instrument.ins_code, deven).await?;
    let mut holders: Vec<MajorHolder> = rows
        .into_iter()
        .map(|row| MajorHolder {
            holder: row.share_holder_name.unwrap_or_default().trim().to_owned(),
            shares: count(row.number_of_shares),
            percent: row.per_of_shares.and_then(decimal_from_f64),
            change: row.change_amount.and_then(decimal_from_f64),
        })
        .collect();
    // Descending by percent, missing last (pandas `sort_values(ascending=False)`).
    holders.sort_by(|a, b| match (a.percent, b.percent) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    Ok(holders)
}

fn expiration(row: &OptionWatchRow) -> Option<NaiveDate> {
    let raw = row.end_date.as_deref()?.trim();
    deven_to_date(raw.parse().ok()?).ok()
}

async fn listed_options(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Vec<OptionWatchRow>, YfError> {
    require_tsetmc(instrument, "options")?;
    let rows = tsetmc::option_market_watch(client, 0).await?;
    Ok(rows
        .into_iter()
        .filter(|r| r.ua_ins_code.as_deref().map(str::trim) == Some(instrument.ins_code.as_str()))
        .collect())
}

/// Expiration dates of options written on the instrument, nearest first.
pub(crate) async fn expirations(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Vec<NaiveDate>, YfError> {
    let mut dates: Vec<NaiveDate> = listed_options(client, instrument)
        .await?
        .iter()
        .filter_map(expiration)
        .collect();
    dates.sort_unstable();
    dates.dedup();
    Ok(dates)
}

/// Unix timestamp (UTC midnight) of an expiration date.
pub(crate) const fn expiration_timestamp(day: NaiveDate) -> i64 {
    day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp()
}

/// Expiration date of a Unix timestamp (UTC calendar date).
pub(crate) fn timestamp_date(ts: i64) -> Result<NaiveDate, YfError> {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.date_naive())
        .ok_or_else(|| YfError::InvalidParams(format!("invalid expiration timestamp {ts}")))
}

#[derive(Clone, Copy)]
enum Leg {
    Call,
    Put,
}

fn option_leg(
    row: &OptionWatchRow,
    leg: Leg,
    expiry: NaiveDate,
    underlying: Option<f64>,
    currency: &Currency,
    display: DisplayCurrency,
) -> OptionContract {
    let (symbol, ins, last, close, prev, bid, ask, bid_size, ask_size, volume, value, oi) =
        match leg {
            Leg::Call => (
                &row.l_val18_afc_c,
                &row.ins_code_c,
                row.p_dr_cot_val_c,
                row.p_closing_c,
                row.price_yesterday_c,
                row.p_me_dem_c,
                row.p_me_of_c,
                row.q_tit_me_dem_c,
                row.q_tit_me_of_c,
                row.q_tot_tran5_j_c,
                row.q_tot_cap_c,
                row.o_p_c,
            ),
            Leg::Put => (
                &row.l_val18_afc_p,
                &row.ins_code_p,
                row.p_dr_cot_val_p,
                row.p_closing_p,
                row.price_yesterday_p,
                row.p_me_dem_p,
                row.p_me_of_p,
                row.q_tit_me_dem_p,
                row.q_tit_me_of_p,
                row.q_tot_tran5_j_p,
                row.q_tot_cap_p,
                row.o_p_p,
            ),
        };
    let in_the_money = match (row.strike_price, underlying) {
        (Some(strike), Some(ua)) => match leg {
            Leg::Call => strike < ua,
            Leg::Put => strike > ua,
        },
        _ => false,
    };
    let change_rial = last.zip(prev).map(|(l, p)| l - p);
    let percent_change = match (change_rial, prev) {
        (Some(c), Some(p)) if p != 0.0 => decimal_from_f64(c / p * 100.0),
        _ => None,
    };
    OptionContract {
        contract_symbol: normalize(symbol.as_deref().unwrap_or("")),
        ins_code: ins.clone().unwrap_or_default(),
        expiration: expiry,
        currency: currency.clone(),
        strike: rial(row.strike_price, display),
        last_price: rial(last, display),
        close: rial(close, display),
        previous_close: rial(prev, display),
        bid: rial(bid, display),
        ask: rial(ask, display),
        bid_size: count(bid_size),
        ask_size: count(ask_size),
        change: rial(change_rial, display),
        percent_change,
        volume: count(volume),
        value: rial(value, display),
        open_interest: count(oi),
        in_the_money,
        contract_size: count(row.contract_size),
    }
}

fn sort_by_strike(contracts: &mut [OptionContract]) {
    contracts.sort_by(|a, b| match (a.strike, b.strike) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
}

/// Calls and puts expiring on `expiry` (nearest expiration when `None`).
pub(crate) async fn option_chain(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    expiry: Option<NaiveDate>,
    display: DisplayCurrency,
) -> Result<OptionChain, YfError> {
    let rows = listed_options(client, instrument).await?;
    let mut dates: Vec<NaiveDate> = rows.iter().filter_map(expiration).collect();
    dates.sort_unstable();
    dates.dedup();
    let Some(nearest) = dates.first().copied() else {
        return Err(YfError::NotFound(format!(
            "no options are listed on {}",
            instrument.symbol
        )));
    };
    let expiry = match expiry {
        None => nearest,
        Some(day) if dates.contains(&day) => day,
        Some(day) => {
            let available: Vec<String> = dates.iter().map(ToString::to_string).collect();
            return Err(YfError::InvalidParams(format!(
                "expiration {day} cannot be found; available expirations are: [{}]",
                available.join(", ")
            )));
        }
    };
    let selected: Vec<&OptionWatchRow> = rows
        .iter()
        .filter(|r| expiration(r) == Some(expiry))
        .collect();
    let first = selected[0];
    let underlying_rial = first.p_dr_cot_val_ua;
    let currency = display.to_currency()?;

    let mut calls: Vec<OptionContract> = selected
        .iter()
        .map(|r| option_leg(r, Leg::Call, expiry, underlying_rial, &currency, display))
        .collect();
    let mut puts: Vec<OptionContract> = selected
        .iter()
        .map(|r| option_leg(r, Leg::Put, expiry, underlying_rial, &currency, display))
        .collect();
    sort_by_strike(&mut calls);
    sort_by_strike(&mut puts);

    Ok(OptionChain {
        expiration: expiry,
        calls,
        puts,
        underlying: OptionUnderlying {
            symbol: instrument.symbol.clone(),
            ins_code: instrument.ins_code.clone(),
            currency,
            regular_market_price: rial(underlying_rial, display),
            close: rial(first.p_closing_ua, display),
            previous_close: rial(first.price_yesterday_ua, display),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiration_timestamps_roundtrip() {
        let day = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
        let ts = expiration_timestamp(day);
        assert_eq!(timestamp_date(ts).unwrap(), day);
        assert_eq!(timestamp_date(ts + 3600).unwrap(), day);
    }

    #[test]
    fn call_moneyness_and_change() {
        let row = OptionWatchRow {
            strike_price: Some(26_000.0),
            end_date: Some("20261021".into()),
            p_dr_cot_val_c: Some(41_500.0),
            price_yesterday_c: Some(37_082.0),
            ..OptionWatchRow::default()
        };
        let irr = DisplayCurrency::Irr.to_currency().unwrap();
        let expiry = expiration(&row).unwrap();
        let call = option_leg(
            &row,
            Leg::Call,
            expiry,
            Some(67_650.0),
            &irr,
            DisplayCurrency::Irr,
        );
        assert!(call.in_the_money);
        assert_eq!(call.change, Some(Decimal::from(4418)));
        let put = option_leg(
            &row,
            Leg::Put,
            expiry,
            Some(67_650.0),
            &irr,
            DisplayCurrency::Irr,
        );
        assert!(!put.in_the_money);
        assert_eq!(put.change, None);
    }
}
