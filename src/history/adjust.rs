//! Corporate-action adjustment matching `yfinance_ir.history`.

use chrono::NaiveDate;
use paft::market::Action;
use paft::money::Currency;

use crate::core::YfClient;
use crate::core::{YfError, decimal_from_f64};
use crate::providers::tsetmc;
use crate::resolve::{InstrumentKind, ResolvedInstrument};

#[derive(Debug, Clone)]
pub struct AdjustEvent {
    pub ex_date: NaiveDate,
    pub factor: f64,
}

#[derive(Debug, Clone)]
pub struct CorporateActions {
    pub ratios: Vec<AdjustEvent>,
    pub dividends: Vec<(NaiveDate, f64)>,
    pub splits: Vec<(NaiveDate, f64)>,
}

pub fn deven_to_date(deven: i64) -> Result<NaiveDate, YfError> {
    let s = format!("{deven:08}");
    if s.len() != 8 {
        return Err(YfError::InvalidData(format!("bad dEven: {deven}")));
    }
    let year: i32 = s[0..4]
        .parse()
        .map_err(|_| YfError::InvalidData(format!("bad dEven year: {deven}")))?;
    let month: u32 = s[4..6]
        .parse()
        .map_err(|_| YfError::InvalidData(format!("bad dEven month: {deven}")))?;
    let day: u32 = s[6..8]
        .parse()
        .map_err(|_| YfError::InvalidData(format!("bad dEven day: {deven}")))?;
    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| YfError::InvalidData(format!("invalid calendar dEven: {deven}")))
}

async fn adjust_events(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<(NaiveDate, f64, f64)>, YfError> {
    let rows = match tsetmc::price_adjust_list(client, ins_code).await {
        Ok(rows) => rows,
        Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let mut events = Vec::new();
    for row in rows {
        let Ok(day) = deven_to_date(row.d_even) else {
            continue;
        };
        let mut prices = Vec::new();
        if let Some(v) = row.p_closing.filter(|v| v.is_finite()) {
            prices.push(v);
        }
        if let Some(v) = row.p_closing_not_adjusted.filter(|v| v.is_finite()) {
            prices.push(v);
        }
        if prices.len() < 2 {
            continue;
        }
        let unadjusted = prices.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let adjusted = prices.iter().copied().fold(f64::INFINITY, f64::min);
        if adjusted <= 0.0 || unadjusted <= 0.0 {
            continue;
        }
        events.push((day, adjusted, unadjusted));
    }
    events.sort_by_key(|(d, _, _)| *d);
    Ok(events)
}

async fn share_events(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<(NaiveDate, f64, f64)>, YfError> {
    let rows = match tsetmc::share_change(client, ins_code).await {
        Ok(rows) => rows,
        Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let mut events = Vec::new();
    for row in rows {
        let Ok(day) = deven_to_date(row.d_even) else {
            continue;
        };
        let Some(old) = row
            .number_of_share_old
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            continue;
        };
        let Some(new) = row
            .number_of_share_new
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            continue;
        };
        if (new - old).abs() > f64::EPSILON {
            events.push((day, old, new));
        }
    }
    events.sort_by_key(|(d, _, _)| *d);
    Ok(events)
}

pub async fn corporate_events(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<CorporateActions, YfError> {
    if !instrument.is_tsetmc() || instrument.kind == InstrumentKind::Index {
        return Ok(CorporateActions {
            ratios: Vec::new(),
            dividends: Vec::new(),
            splits: Vec::new(),
        });
    }
    let infer_bonus = instrument.kind != InstrumentKind::Etf;
    let adjust = adjust_events(client, &instrument.ins_code).await?;
    let shares = if infer_bonus {
        share_events(client, &instrument.ins_code).await?
    } else {
        Vec::new()
    };

    let mut ratios = Vec::new();
    let mut dividends = Vec::new();
    let mut splits = Vec::new();
    let mut matched = vec![false; shares.len()];

    for (day, adjusted, unadjusted) in adjust {
        ratios.push(AdjustEvent {
            ex_date: day,
            factor: adjusted / unadjusted,
        });
        let index = shares.iter().enumerate().find_map(|(i, (sday, _, _))| {
            if matched[i] {
                return None;
            }
            let delta = (*sday - day).num_days().abs();
            if delta <= 3 { Some(i) } else { None }
        });
        if let Some(i) = index {
            matched[i] = true;
            let (_, old, new) = shares[i];
            splits.push((day, new / old));
        } else {
            dividends.push((day, unadjusted - adjusted));
        }
    }

    for (i, (day, old, new)) in shares.iter().enumerate() {
        if matched[i] {
            continue;
        }
        splits.push((*day, new / old));
        ratios.push(AdjustEvent {
            ex_date: *day,
            factor: old / new,
        });
    }
    ratios.sort_by_key(|e| e.ex_date);
    dividends.sort_by_key(|(d, _)| *d);
    splits.sort_by_key(|(d, _)| *d);

    Ok(CorporateActions {
        ratios,
        dividends,
        splits,
    })
}

/// Factor for each bar date: product of ratios of all *later* events.
pub fn adjust_factors(dates: &[NaiveDate], ratios: &[AdjustEvent]) -> Vec<f64> {
    let mut factors = vec![1.0_f64; dates.len()];
    for event in ratios {
        for (i, date) in dates.iter().enumerate() {
            if *date < event.ex_date {
                factors[i] *= event.factor;
            }
        }
    }
    factors
}

/// Re-key action amounts onto the first bar at or after each ex-date.
pub fn on_next_bar(dates: &[NaiveDate], actions: &[(NaiveDate, f64)]) -> Vec<f64> {
    let mut out = vec![0.0_f64; dates.len()];
    if dates.is_empty() || actions.is_empty() {
        return out;
    }
    for (ex, amount) in actions {
        let idx = dates.partition_point(|d| d < ex);
        if idx < dates.len() {
            out[idx] = *amount;
        }
    }
    out
}

fn ratio_to_split_parts(ratio: f64) -> Option<(std::num::NonZeroU32, std::num::NonZeroU32)> {
    const SCALE: u32 = 1_000_000;
    if !ratio.is_finite() || ratio <= 0.0 {
        return None;
    }
    // Approximate new/old as an irreducible fraction with millionths precision.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "split ratios are positive and scaled to millionths"
    )]
    let numerator = (ratio * f64::from(SCALE)).round() as u32;
    if numerator == 0 {
        return None;
    }
    let mut a = numerator;
    let mut b = SCALE;
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    let gcd = a;
    let num = std::num::NonZeroU32::new(numerator / gcd)?;
    let den = std::num::NonZeroU32::new(SCALE / gcd)?;
    Some((num, den))
}

pub fn actions_to_paft(
    dates: &[NaiveDate],
    dividends: &[f64],
    splits: &[f64],
    currency: &Currency,
) -> Result<Vec<Action>, YfError> {
    use paft::money::Price;

    let mut out = Vec::new();
    for (i, date) in dates.iter().enumerate() {
        let div = dividends.get(i).copied().unwrap_or(0.0);
        let split = splits.get(i).copied().unwrap_or(0.0);
        if div.abs() > f64::EPSILON {
            let amount = decimal_from_f64(div)
                .ok_or_else(|| YfError::InvalidData(format!("bad dividend at {date}")))?;
            out.push(Action::Dividend {
                date: *date,
                amount: Price::new(amount, currency.clone()),
            });
        }
        if split.abs() > f64::EPSILON {
            let Some((numerator, denominator)) = ratio_to_split_parts(split) else {
                continue;
            };
            out.push(Action::Split {
                date: *date,
                numerator,
                denominator,
            });
        }
    }
    Ok(out)
}
