//! Intraday bars rebuilt from TSETMC's trade feed (`yfinance_ir.intraday`).
//!
//! TSETMC publishes no intraday OHLCV. `Trade/GetTradeHistory/{ins}/{dEven}/false` lists
//! every trade of a past session and `Trade/GetTrade/{ins}` those of the latest one. With
//! cancelled rows dropped and each `nTran` kept once, the trades reproduce TSETMC's daily
//! bar. A bar starts on its interval boundary of the Tehran wall clock and only buckets
//! that traded get a bar. One request per trading day, so a call spans at most
//! [`MAX_DAYS`] calendar days.
//!
//! A day that answers HTTP 500 or an empty list is fetched again in a later pass; the
//! pause between passes doubles from 0.5 s up to 30 s over [`ATTEMPTS`] passes, then
//! the call fails, since a missing day would read as "no trading".

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use paft::market::requests::history::Interval;

use crate::core::{YfClient, YfError, deven_to_date};
use crate::providers::tsetmc;
use crate::providers::tsetmc::wire::TradeRow;
use crate::resolve::ResolvedInstrument;

/// Calendar days one intraday call may span (`period="3mo"` is 92 days).
pub const MAX_DAYS: i64 = 92;
/// Passes over the days that have not answered yet.
pub const ATTEMPTS: u32 = 12;
const RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// Bucket width in seconds for supported intraday intervals.
///
/// Boundaries are multiples of this width from Tehran midnight, so a 4-hour
/// candle that trades at 09:00 is labeled 08:00.
pub const fn bucket_seconds(interval: Interval) -> Option<u32> {
    match interval {
        Interval::I1s => Some(1),
        Interval::I2s => Some(2),
        Interval::I3s => Some(3),
        Interval::I5s => Some(5),
        Interval::I6s => Some(6),
        Interval::I10s => Some(10),
        Interval::I15s => Some(15),
        Interval::I30s => Some(30),
        Interval::I90s => Some(90),
        Interval::I1m => Some(60),
        Interval::I2m => Some(120),
        Interval::I3m => Some(180),
        Interval::I5m => Some(300),
        Interval::I6m => Some(360),
        Interval::I10m => Some(600),
        Interval::I15m => Some(900),
        Interval::I30m => Some(1_800),
        Interval::I90m => Some(5_400),
        Interval::I1h => Some(3_600),
        Interval::I2h => Some(7_200),
        Interval::I3h => Some(10_800),
        Interval::I4h => Some(14_400),
        Interval::I6h => Some(21_600),
        Interval::I8h => Some(28_800),
        Interval::I12h => Some(43_200),
        _ => None,
    }
}

/// One trading session to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub day: NaiveDate,
    pub ins_code: String,
    pub latest: bool,
}

/// One raw intraday bar on the naive Tehran wall clock (Rial prices).
#[derive(Debug, Clone, PartialEq)]
pub struct IntradayBar {
    pub start: NaiveDateTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub value: f64,
    pub count: u64,
}

/// `(first, last)` session days, both inclusive; `end` is exclusive.
pub fn window(
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    today_tehran: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), YfError> {
    let limit = format!("intraday history spans at most 3 months ({MAX_DAYS} days) per call");
    let Some(first) = start else {
        return Err(YfError::InvalidParams(format!(
            "{limit}; use a range from 1d to 3mo or a start date"
        )));
    };
    let last = end.map_or(today_tehran, |e| e.pred_opt().unwrap_or(e));
    let span = (last - first).num_days();
    if span > MAX_DAYS {
        return Err(YfError::InvalidParams(format!(
            "{limit}; {first} to {last} is {span} days"
        )));
    }
    Ok((first, last))
}

/// Every day the instrument traded, oldest first (alternate listings included).
pub async fn sessions(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<Vec<Session>, YfError> {
    let mut days: BTreeMap<NaiveDate, String> = BTreeMap::new();
    let codes = instrument
        .alt_ins_codes
        .iter()
        .chain(std::iter::once(&instrument.ins_code));
    for code in codes {
        let rows = match tsetmc::closing_price_daily_list(client, code, 0).await {
            Ok(rows) => rows,
            Err(YfError::MissingData(_) | YfError::NotFound(_) | YfError::ServerError { .. }) => {
                continue;
            }
            Err(err) => return Err(err),
        };
        for row in rows {
            if row.z_tot_tran.unwrap_or(0.0) > 0.0 {
                days.insert(deven_to_date(row.d_even)?, code.clone());
            }
        }
    }
    // The running session is in GetClosingPriceInfo before it reaches the daily list.
    let quote = tsetmc::closing_price_info(client, &instrument.ins_code).await?;
    let latest = quote
        .d_even
        .filter(|d| *d > 0)
        .map(deven_to_date)
        .transpose()?;
    if let Some(day) = latest
        && quote.z_tot_tran.unwrap_or(0.0) > 0.0
    {
        days.insert(day, instrument.ins_code.clone());
    }
    Ok(days
        .into_iter()
        .map(|(day, ins_code)| Session {
            day,
            ins_code,
            latest: Some(day) == latest,
        })
        .collect())
}

/// One request; `Ok(None)` when TSETMC answered HTTP 500 or no rows.
async fn attempt(client: &YfClient, session: &Session) -> Result<Option<Vec<TradeRow>>, YfError> {
    let result = if session.latest {
        tsetmc::trades(client, &session.ins_code).await
    } else {
        tsetmc::trade_history(
            client,
            &session.ins_code,
            crate::core::date_to_deven(session.day),
        )
        .await
    };
    let rows = match result {
        Ok(rows) => rows,
        Err(YfError::ServerError { status: 500, .. }) => Vec::new(),
        Err(err) => return Err(err),
    };
    Ok(if rows.is_empty() { None } else { Some(rows) })
}

fn pause_before(pass: u32) -> Duration {
    let factor = 2_u32.saturating_pow(pass.saturating_sub(1));
    RETRY_DELAY.saturating_mul(factor).min(MAX_RETRY_DELAY)
}

/// `reduce(day, trades)` for every session, in passes over the sessions still missing.
pub async fn fetch_passes<T, F, Fut, R>(
    sessions: &[Session],
    mut fetch_one: F,
    reduce: R,
) -> Result<BTreeMap<NaiveDate, T>, YfError>
where
    F: FnMut(Session) -> Fut,
    Fut: Future<Output = Result<Option<Vec<TradeRow>>, YfError>>,
    R: Fn(NaiveDate, &[TradeRow]) -> T,
{
    let mut done = BTreeMap::new();
    let mut pending: Vec<Session> = sessions.to_vec();
    for pass in 0..ATTEMPTS {
        if pass > 0 {
            tokio::time::sleep(pause_before(pass)).await;
        }
        let mut missing = Vec::new();
        for session in pending {
            match fetch_one(session.clone()).await? {
                Some(rows) => {
                    done.insert(session.day, reduce(session.day, &rows));
                }
                None => missing.push(session),
            }
        }
        pending = missing;
        if pending.is_empty() {
            return Ok(done);
        }
    }
    let failed: Vec<String> = pending.iter().map(|s| s.day.to_string()).collect();
    Err(YfError::MissingData(format!(
        "TSETMC returned no trades for {} on {} in {ATTEMPTS} attempts; try again later",
        pending[0].ins_code,
        failed.join(", ")
    )))
}

/// Aggregate one session's trades into bars of `bucket` seconds.
pub fn day_bars(day: NaiveDate, rows: &[TradeRow], bucket: u32) -> Vec<IntradayBar> {
    let mut seen: HashSet<Option<i64>> = HashSet::new();
    let mut trades: Vec<(i64, Option<i64>, f64, f64)> = rows
        .iter()
        .filter(|r| r.canceled.unwrap_or(0) == 0)
        .filter(|r| seen.insert(r.n_tran))
        .filter_map(|r| Some((r.h_even?, r.n_tran, r.p_tran?, r.q_tit_tran?)))
        .collect();
    trades.sort_by_key(|(h, n, _, _)| (*h, *n));

    let mut buckets: BTreeMap<u32, IntradayBar> = BTreeMap::new();
    for (h_even, _, price, volume) in trades {
        let Ok(clock) = u32::try_from(h_even) else {
            continue;
        };
        let seconds = clock / 10_000 * 3600 + clock / 100 % 100 * 60 + clock % 100;
        let slot = seconds - seconds % bucket;
        let Some(start) = NaiveTime::from_num_seconds_from_midnight_opt(slot, 0) else {
            continue;
        };
        buckets
            .entry(slot)
            .and_modify(|bar| {
                bar.high = bar.high.max(price);
                bar.low = bar.low.min(price);
                bar.close = price;
                bar.volume += volume;
                bar.value = price.mul_add(volume, bar.value);
                bar.count += 1;
            })
            .or_insert_with(|| IntradayBar {
                start: day.and_time(start),
                open: price,
                high: price,
                low: price,
                close: price,
                volume,
                value: price * volume,
                count: 1,
            });
    }
    buckets.into_values().collect()
}

/// Raw bars for the window plus every traded session day (for action placement).
pub async fn bars(
    client: &YfClient,
    instrument: &ResolvedInstrument,
    first: NaiveDate,
    last: NaiveDate,
    bucket: u32,
) -> Result<(Vec<IntradayBar>, Vec<NaiveDate>), YfError> {
    let all = sessions(client, instrument).await?;
    let wanted: Vec<Session> = all
        .iter()
        .filter(|s| first <= s.day && s.day <= last)
        .cloned()
        .collect();
    let fetched = fetch_passes(
        &wanted,
        |session| async move { attempt(client, &session).await },
        |day, rows| day_bars(day, rows, bucket),
    )
    .await?;
    let bars = fetched.into_values().flatten().collect();
    Ok((bars, all.into_iter().map(|s| s.day).collect()))
}

/// Intraday action placement: first session at or after each ex-date (dropping sessions
/// before the first bar's day), then the first bar at or after that session.
pub fn on_session_then_bar(
    sessions: &[NaiveDate],
    bar_days: &[NaiveDate],
    events: &[(NaiveDate, f64)],
) -> Vec<f64> {
    let mut out = vec![0.0; bar_days.len()];
    let Some(first_bar_day) = bar_days.first() else {
        return out;
    };
    for (ex, amount) in events {
        let pos = sessions.partition_point(|d| d < ex);
        let Some(landed) = sessions.get(pos) else {
            continue;
        };
        if landed < first_bar_day {
            continue;
        }
        let idx = bar_days.partition_point(|d| d < landed);
        if idx < out.len() {
            out[idx] = *amount;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn trade(n: i64, h: i64, q: f64, p: f64, canceled: i64) -> TradeRow {
        TradeRow {
            n_tran: Some(n),
            h_even: Some(h),
            q_tit_tran: Some(q),
            p_tran: Some(p),
            canceled: Some(canceled),
        }
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 20).unwrap()
    }

    #[test]
    fn bars_drop_cancelled_and_duplicate_trades() {
        let rows = vec![
            trade(1, 90_001, 100.0, 10.0, 0),
            trade(2, 90_230, 50.0, 12.0, 0),
            trade(2, 90_230, 50.0, 12.0, 0),
            trade(3, 90_400, 70.0, 9.0, 1),
            trade(4, 90_459, 30.0, 11.0, 0),
            trade(5, 90_500, 10.0, 13.0, 0),
        ];
        let bars = day_bars(day(), &rows, 300);
        assert_eq!(bars.len(), 2);
        let first = &bars[0];
        assert_eq!(first.start, day().and_hms_opt(9, 0, 0).unwrap());
        assert!((first.open - 10.0).abs() < f64::EPSILON);
        assert!((first.high - 12.0).abs() < f64::EPSILON);
        assert!((first.low - 10.0).abs() < f64::EPSILON);
        assert!((first.close - 11.0).abs() < f64::EPSILON);
        assert!((first.volume - 180.0).abs() < f64::EPSILON);
        assert_eq!(first.count, 3);
        assert_eq!(bars[1].start, day().and_hms_opt(9, 5, 0).unwrap());
    }

    #[test]
    fn ninety_minute_buckets_align_to_midnight() {
        let rows = vec![
            trade(1, 92_959, 1.0, 1.0, 0),
            trade(2, 102_959, 1.0, 2.0, 0),
            trade(3, 103_000, 1.0, 3.0, 0),
        ];
        let bars = day_bars(day(), &rows, 5400);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].start, day().and_hms_opt(9, 0, 0).unwrap());
        assert_eq!(bars[0].count, 2);
        assert_eq!(bars[1].start, day().and_hms_opt(10, 30, 0).unwrap());
    }

    #[test]
    fn second_and_four_hour_buckets_follow_the_clock() {
        assert_eq!(bucket_seconds(Interval::I1s), Some(1));
        assert_eq!(bucket_seconds(Interval::I4h), Some(14_400));
        assert_eq!(bucket_seconds(Interval::D1), None);
        let rows = vec![
            trade(1, 90_000, 1.0, 10.0, 0),
            trade(2, 90_001, 1.0, 11.0, 0),
            trade(3, 123_000, 1.0, 12.0, 0),
        ];
        let seconds = day_bars(day(), &rows[..2], 1);
        assert_eq!(seconds.len(), 2);
        assert_eq!(seconds[0].start, day().and_hms_opt(9, 0, 0).unwrap());
        assert_eq!(seconds[1].start, day().and_hms_opt(9, 0, 1).unwrap());
        let hours = day_bars(day(), &rows, 14_400);
        assert_eq!(hours[0].start, day().and_hms_opt(8, 0, 0).unwrap());
        assert_eq!(hours[1].start, day().and_hms_opt(12, 0, 0).unwrap());
    }

    #[test]
    fn wider_buckets_still_floor_from_midnight() {
        let rows = vec![trade(1, 90_000, 1.0, 10.0, 0)];
        for (interval, hour) in [
            (Interval::I3m, 9),
            (Interval::I6m, 9),
            (Interval::I10m, 9),
            (Interval::I2h, 8),
            (Interval::I3h, 9),
            (Interval::I6h, 6),
            (Interval::I8h, 8),
            (Interval::I12h, 0),
        ] {
            let bucket = bucket_seconds(interval).unwrap();
            let bars = day_bars(day(), &rows, bucket);
            assert_eq!(
                bars[0].start,
                day().and_hms_opt(hour, 0, 0).unwrap(),
                "{interval}"
            );
        }
    }

    #[test]
    fn window_requires_start_and_caps_span() {
        let today = day();
        assert!(matches!(
            window(None, None, today),
            Err(YfError::InvalidParams(_))
        ));
        let start = today - chrono::Duration::days(93);
        assert!(window(Some(start), None, today).is_err());
        let (first, last) = window(Some(today), today.succ_opt(), today).unwrap();
        assert_eq!((first, last), (today, today));
    }

    #[test]
    fn pauses_double_and_cap() {
        assert_eq!(pause_before(1), Duration::from_millis(500));
        assert_eq!(pause_before(2), Duration::from_secs(1));
        assert_eq!(pause_before(11), Duration::from_secs(30));
    }

    #[test]
    fn actions_land_on_first_session_then_first_bar() {
        let d = |m, dd| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        let sessions = [d(9, 1), d(9, 3), d(9, 5)];
        let bar_days = [d(9, 3), d(9, 3), d(9, 5)];
        let out = on_session_then_bar(&sessions, &bar_days, &[(d(9, 2), 7.0), (d(8, 1), 1.0)]);
        assert_eq!(out, vec![7.0, 0.0, 0.0]);
    }

    #[tokio::test(start_paused = true)]
    async fn passes_retry_missing_days_then_succeed() {
        let calls = AtomicU32::new(0);
        let sessions = vec![Session {
            day: day(),
            ins_code: "1".into(),
            latest: false,
        }];
        let out = fetch_passes(
            &sessions,
            |_| {
                let n = calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    Ok(if n < 2 {
                        None
                    } else {
                        Some(vec![trade(1, 90_000, 1.0, 5.0, 0)])
                    })
                }
            },
            |d, rows| day_bars(d, rows, 60),
        )
        .await
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(out[&day()].len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn passes_give_up_after_all_attempts() {
        let calls = AtomicU32::new(0);
        let sessions = vec![Session {
            day: day(),
            ins_code: "1".into(),
            latest: false,
        }];
        let err = fetch_passes(
            &sessions,
            |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(None) }
            },
            |d, rows| day_bars(d, rows, 60),
        )
        .await
        .unwrap_err();
        assert_eq!(calls.load(Ordering::SeqCst), ATTEMPTS);
        assert!(matches!(err, YfError::MissingData(_)));
    }
}
