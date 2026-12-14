//! Corporate-action adjustment matching `yfinance_ir.history`.

use chrono::NaiveDate;
use paft::market::Action;
use paft::money::Price;

use crate::core::prefs::DisplayCurrency;
use crate::core::{YfClient, YfError, decimal_from_rial, deven_to_date};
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

/// Express a new/old share ratio as the simplest fraction within `1e-12` relative error
/// (continued-fraction convergents), so share-count ratios such as `25/18` stay exact.
fn ratio_to_split_parts(ratio: f64) -> Option<(std::num::NonZeroU32, std::num::NonZeroU32)> {
    if !ratio.is_finite() || ratio <= 0.0 {
        return None;
    }
    let limit = f64::from(u32::MAX);
    let (mut p0, mut q0, mut p1, mut q1) = (0.0_f64, 1.0_f64, 1.0_f64, 0.0_f64);
    let mut x = ratio;
    let mut best = None;
    for _ in 0..64 {
        let a = x.floor();
        let (p2, q2) = (a.mul_add(p1, p0), a.mul_add(q1, q0));
        if p2 > limit || q2 > limit {
            break;
        }
        best = Some((p2, q2));
        if ((p2 / q2) - ratio).abs() <= 1e-12 * ratio {
            break;
        }
        let frac = x - a;
        if frac <= f64::EPSILON {
            break;
        }
        x = frac.recip();
        (p0, q0, p1, q1) = (p1, q1, p2, q2);
    }
    let (p, q) = best?;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "convergents are positive integers bounded by u32::MAX"
    )]
    let parts = (p as u32, q as u32);
    Some((
        std::num::NonZeroU32::new(parts.0)?,
        std::num::NonZeroU32::new(parts.1)?,
    ))
}

/// Map per-bar Rial dividend amounts and split ratios into `paft` actions.
pub fn actions_to_paft(
    dates: &[NaiveDate],
    dividends: &[f64],
    splits: &[f64],
    display: DisplayCurrency,
) -> Result<Vec<Action>, YfError> {
    let currency = display.to_currency()?;
    let mut out = Vec::new();
    for (i, date) in dates.iter().enumerate() {
        let div = dividends.get(i).copied().unwrap_or(0.0);
        let split = splits.get(i).copied().unwrap_or(0.0);
        if div.abs() > f64::EPSILON {
            let amount = decimal_from_rial(div, display)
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

/// Corporate actions keyed by their ex-date (not re-keyed onto bars), oldest first.
///
/// Matches `yfinance_ir.history.fetch_actions` (`Ticker.dividends` / `Ticker.splits`).
pub fn actions_by_ex_date(
    corporate: &CorporateActions,
    display: DisplayCurrency,
) -> Result<Vec<Action>, YfError> {
    let mut days: Vec<NaiveDate> = corporate
        .dividends
        .iter()
        .chain(corporate.splits.iter())
        .map(|(d, _)| *d)
        .collect();
    days.sort_unstable();
    days.dedup();
    let amount_on = |events: &[(NaiveDate, f64)], day: NaiveDate| {
        events
            .iter()
            .rev()
            .find(|(d, _)| *d == day)
            .map_or(0.0, |(_, v)| *v)
    };
    let dividends: Vec<f64> = days
        .iter()
        .map(|d| amount_on(&corporate.dividends, *d))
        .collect();
    let splits: Vec<f64> = days
        .iter()
        .map(|d| amount_on(&corporate.splits, *d))
        .collect();
    actions_to_paft(&days, &dividends, &splits, display)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_ratios_become_exact_fractions() {
        let parts = |r: f64| {
            let (n, d) = ratio_to_split_parts(r).unwrap();
            (n.get(), d.get())
        };
        assert_eq!(parts(25.0 / 18.0), (25, 18));
        assert_eq!(parts(129.0 / 79.0), (129, 79));
        assert_eq!(parts(1.35), (27, 20));
        assert_eq!(parts(2.0), (2, 1));
        assert!(ratio_to_split_parts(0.0).is_none());
        assert!(ratio_to_split_parts(f64::NAN).is_none());
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn factors_are_reverse_cumulative_products() {
        let dates = [day(2024, 1, 1), day(2024, 2, 1), day(2024, 3, 1)];
        let ratios = [
            AdjustEvent {
                ex_date: day(2024, 2, 1),
                factor: 0.5,
            },
            AdjustEvent {
                ex_date: day(2024, 3, 1),
                factor: 0.8,
            },
        ];
        let f = adjust_factors(&dates, &ratios);
        assert!((f[0] - 0.4).abs() < 1e-12);
        assert!((f[1] - 0.8).abs() < 1e-12);
        assert!((f[2] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn actions_land_on_next_bar() {
        let dates = [day(2024, 1, 1), day(2024, 1, 3)];
        let out = on_next_bar(&dates, &[(day(2024, 1, 2), 100.0), (day(2024, 2, 1), 5.0)]);
        assert_eq!(out, vec![0.0, 100.0]);
    }

    #[test]
    fn ex_date_actions_scale_to_toman() {
        let corporate = CorporateActions {
            ratios: Vec::new(),
            dividends: vec![(day(2024, 1, 2), 1500.0)],
            splits: vec![(day(2024, 5, 1), 2.0)],
        };
        let actions = actions_by_ex_date(&corporate, DisplayCurrency::Irt).unwrap();
        assert_eq!(actions.len(), 2);
        match &actions[0] {
            Action::Dividend { date, amount } => {
                assert_eq!(*date, day(2024, 1, 2));
                assert_eq!(amount.amount(), rust_decimal::Decimal::from(150));
                assert_eq!(amount.currency().code(), "IRT");
            }
            other => panic!("expected dividend, got {other:?}"),
        }
        assert!(matches!(actions[1], Action::Split { .. }));
    }
}
