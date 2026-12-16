//! Daily candles rolled up into the chart intervals above one day.
//!
//! Weekly buckets start on Saturday (the Tehran trading week). Month, quarter,
//! half-year and year buckets follow the Gregorian calendar, which is how the
//! candle dates are stored. A 5-day bar is five consecutive trading sessions,
//! counted from the oldest session in the series so the boundaries stay put
//! when the requested window changes.
//!
//! Each daily bar is adjusted on its own session before the roll-up, so a
//! capital change inside the bucket scales only the sessions before it.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use paft::market::requests::history::Interval;

use super::{RawBar, Window, midnight_utc};

/// Intervals built by grouping daily sessions.
pub(super) const fn is_higher_timeframe(interval: Interval) -> bool {
    matches!(
        interval,
        Interval::D5
            | Interval::W1
            | Interval::M1
            | Interval::M3
            | Interval::M6
            | Interval::Y1
            | Interval::Y2
            | Interval::Y5
            | Interval::Y10
    )
}

/// One rolled-up bar. `start` is the bucket label; `last` is its final session.
pub struct Bucket {
    pub start: NaiveDate,
    pub last: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub close_unadj: f64,
    pub volume: f64,
    pub dividend: f64,
    pub split: f64,
}

impl Bucket {
    pub(super) fn to_bar(&self) -> RawBar {
        RawBar {
            day: self.start,
            ts: midnight_utc(self.start),
            open: self.open,
            high: self.high,
            low: self.low,
            close: self.close,
            close_unadj: self.close_unadj,
            volume: self.volume,
        }
    }
}

/// Group `bars` (oldest first). `divs` and `splits` align with `bars`; a missing
/// entry is treated as none. Split ratios inside one bucket are compounded.
pub(super) fn aggregate(
    bars: &[RawBar],
    divs: &[f64],
    splits: &[f64],
    interval: Interval,
) -> Vec<Bucket> {
    let mut out: Vec<Bucket> = Vec::new();
    for (i, bar) in bars.iter().enumerate() {
        let start = bucket_start(interval, bars, i);
        let div = divs.get(i).copied().unwrap_or(0.0);
        let split = splits.get(i).copied().unwrap_or(0.0);
        if let Some(last) = out.last_mut()
            && last.start == start
        {
            last.last = bar.day;
            last.high = last.high.max(bar.high);
            last.low = last.low.min(bar.low);
            last.close = bar.close;
            last.close_unadj = bar.close_unadj;
            last.volume += bar.volume;
            last.dividend += div;
            last.split = merge_split(last.split, split);
        } else {
            out.push(Bucket {
                start,
                last: bar.day,
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
                close_unadj: bar.close_unadj,
                volume: bar.volume,
                dividend: div,
                split,
            });
        }
    }
    out
}

/// Keep buckets that overlap `window`. `end` is exclusive.
pub(super) fn overlaps(window: &Window, bucket: &Bucket) -> bool {
    let day_ok = window.start.is_none_or(|start| bucket.last >= start)
        && window.end.is_none_or(|end| bucket.start < end);
    let ts_ok = window.instants.is_none_or(|(start, end)| {
        let period_start = midnight_utc(bucket.start);
        let period_end = midnight_utc(bucket.last.succ_opt().unwrap_or(bucket.last));
        period_start < end && period_end > start
    });
    day_ok && ts_ok
}

fn bucket_start(interval: Interval, bars: &[RawBar], index: usize) -> NaiveDate {
    let day = bars[index].day;
    match interval {
        Interval::D5 => bars[(index / 5) * 5].day,
        Interval::W1 => week_start(day),
        Interval::M1 => month_start(day, 1),
        Interval::M3 => month_start(day, 3),
        Interval::M6 => month_start(day, 6),
        Interval::Y1 => year_start(day, 1),
        Interval::Y2 => year_start(day, 2),
        Interval::Y5 => year_start(day, 5),
        Interval::Y10 => year_start(day, 10),
        _ => day,
    }
}

/// Saturday-start week, matching the Tehran trading week.
fn week_start(day: NaiveDate) -> NaiveDate {
    let since_saturday = match day.weekday() {
        Weekday::Sat => 0,
        Weekday::Sun => 1,
        Weekday::Mon => 2,
        Weekday::Tue => 3,
        Weekday::Wed => 4,
        Weekday::Thu => 5,
        Weekday::Fri => 6,
    };
    day - Duration::days(since_saturday)
}

fn month_start(day: NaiveDate, span: u32) -> NaiveDate {
    let month = (day.month() - 1) / span * span + 1;
    NaiveDate::from_ymd_opt(day.year(), month, 1).unwrap_or(day)
}

fn year_start(day: NaiveDate, span: i32) -> NaiveDate {
    let year = day.year() - day.year().rem_euclid(span);
    NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(day)
}

fn merge_split(existing: f64, next: f64) -> f64 {
    let has = |v: f64| v.abs() > f64::EPSILON;
    match (has(existing), has(next)) {
        (true, true) => existing * next,
        (false, true) => next,
        _ => existing,
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Utc};

    use super::super::{RawBar, Window, midnight_utc};
    use super::{aggregate, is_higher_timeframe, overlaps, week_start};
    use paft::market::requests::history::Interval;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn session(date: NaiveDate, open: f64, high: f64, low: f64, close: f64, volume: f64) -> RawBar {
        RawBar {
            day: date,
            ts: midnight_utc(date),
            open,
            high,
            low,
            close,
            close_unadj: close,
            volume,
        }
    }

    #[test]
    fn week_starts_on_saturday() {
        assert_eq!(week_start(day(2024, 9, 28)), day(2024, 9, 28));
        assert_eq!(week_start(day(2024, 9, 29)), day(2024, 9, 28));
        assert_eq!(week_start(day(2024, 10, 2)), day(2024, 9, 28));
        assert_eq!(week_start(day(2024, 10, 5)), day(2024, 10, 5));
    }

    #[test]
    fn weekly_bar_merges_ohlc_and_compounds_splits() {
        let bars = vec![
            session(day(2024, 9, 28), 10.0, 12.0, 9.0, 11.0, 100.0),
            session(day(2024, 9, 29), 11.0, 15.0, 10.0, 14.0, 50.0),
            session(day(2024, 10, 5), 14.0, 16.0, 13.0, 15.0, 20.0),
        ];
        let buckets = aggregate(&bars, &[1.0, 0.0, 0.0], &[2.0, 1.5, 0.0], Interval::W1);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].start, day(2024, 9, 28));
        assert_eq!(buckets[0].last, day(2024, 9, 29));
        assert!((buckets[0].open - 10.0).abs() < f64::EPSILON);
        assert!((buckets[0].high - 15.0).abs() < f64::EPSILON);
        assert!((buckets[0].low - 9.0).abs() < f64::EPSILON);
        assert!((buckets[0].close - 14.0).abs() < f64::EPSILON);
        assert!((buckets[0].volume - 150.0).abs() < f64::EPSILON);
        assert!((buckets[0].dividend - 1.0).abs() < f64::EPSILON);
        assert!((buckets[0].split - 3.0).abs() < f64::EPSILON);
        assert_eq!(buckets[1].start, day(2024, 10, 5));
    }

    #[test]
    fn five_day_groups_follow_the_series_not_the_calendar() {
        let bars: Vec<RawBar> = (1..=7)
            .map(|d| session(day(2024, 9, d), 1.0, 1.0, 1.0, f64::from(d), 1.0))
            .collect();
        let buckets = aggregate(&bars, &[], &[], Interval::D5);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].start, day(2024, 9, 1));
        assert_eq!(buckets[0].last, day(2024, 9, 5));
        assert!((buckets[0].close - 5.0).abs() < f64::EPSILON);
        assert_eq!(buckets[1].start, day(2024, 9, 6));
        assert_eq!(buckets[1].last, day(2024, 9, 7));
    }

    #[test]
    fn calendar_buckets_use_gregorian_boundaries() {
        let sample = session(day(2024, 8, 15), 1.0, 1.0, 1.0, 1.0, 1.0);
        let bars = [sample];
        assert_eq!(
            aggregate(&bars, &[], &[], Interval::M1)[0].start,
            day(2024, 8, 1)
        );
        assert_eq!(
            aggregate(&bars, &[], &[], Interval::M3)[0].start,
            day(2024, 7, 1)
        );
        assert_eq!(
            aggregate(&bars, &[], &[], Interval::M6)[0].start,
            day(2024, 7, 1)
        );
        assert_eq!(
            aggregate(&bars, &[], &[], Interval::Y1)[0].start,
            day(2024, 1, 1)
        );
        let later = [session(day(2025, 3, 1), 1.0, 1.0, 1.0, 1.0, 1.0)];
        assert_eq!(
            aggregate(&later, &[], &[], Interval::Y2)[0].start,
            day(2024, 1, 1)
        );
        assert_eq!(
            aggregate(&later, &[], &[], Interval::Y5)[0].start,
            day(2025, 1, 1)
        );
        assert_eq!(
            aggregate(&bars, &[], &[], Interval::Y10)[0].start,
            day(2020, 1, 1)
        );
        assert!(is_higher_timeframe(Interval::W1));
        assert!(!is_higher_timeframe(Interval::D1));
        assert!(!is_higher_timeframe(Interval::I4h));
    }

    #[test]
    fn overlap_keeps_a_bucket_that_straddles_the_window() {
        let bars = vec![
            session(day(2024, 9, 28), 1.0, 1.0, 1.0, 1.0, 1.0),
            session(day(2024, 10, 2), 1.0, 1.0, 1.0, 1.0, 1.0),
        ];
        let bucket = &aggregate(&bars, &[], &[], Interval::W1)[0];
        let window = Window {
            start: Some(day(2024, 10, 1)),
            end: Some(day(2024, 10, 3)),
            instants: None,
        };
        assert!(overlaps(&window, bucket));
        let missed = Window {
            start: Some(day(2024, 10, 6)),
            end: None,
            instants: None,
        };
        assert!(!overlaps(&missed, bucket));
        let instants = Window {
            start: None,
            end: None,
            instants: Some((
                Utc.with_ymd_and_hms(2024, 9, 29, 0, 0, 0).unwrap(),
                Utc.with_ymd_and_hms(2024, 10, 1, 0, 0, 0).unwrap(),
            )),
        };
        assert!(overlaps(&instants, bucket));
    }
}
