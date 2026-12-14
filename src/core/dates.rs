//! Gregorian / Jalali / TSETMC `dEven` helpers.

use chrono::{Datelike, NaiveDate};

use crate::core::YfError;
use crate::core::prefs::CalendarPref;

/// Convert TSETMC `dEven` (`YYYYMMDD`) to a Gregorian [`NaiveDate`].
///
/// # Errors
/// Returns [`YfError::InvalidData`] for impossible calendar values.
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

/// Convert a Gregorian date to TSETMC `dEven`.
#[must_use]
pub fn date_to_deven(day: NaiveDate) -> i64 {
    i64::from(day.year()) * 10_000 + i64::from(day.month()) * 100 + i64::from(day.day())
}

/// Format a Gregorian date as zero-padded Jalali `YYYY-MM-DD`.
#[must_use]
pub fn to_jalali(day: NaiveDate) -> String {
    let (jy, jm, jd) = gregorian_to_jalali(day.year(), day.month(), day.day());
    format!("{jy:04}-{jm:02}-{jd:02}")
}

/// Convert a Jalali Y/M/D to Gregorian [`NaiveDate`].
///
/// # Errors
/// Returns [`YfError::InvalidData`] when the Jalali date is invalid.
pub fn jalali_to_gregorian(year: i32, month: u32, day: u32) -> Result<NaiveDate, YfError> {
    if !(1..=12).contains(&month) || day == 0 || day > 31 {
        return Err(YfError::InvalidData(format!(
            "invalid Jalali date: {year}/{month}/{day}"
        )));
    }
    let (gy, gm, gd) = jalali_to_gregorian_parts(year, month, day);
    let date = NaiveDate::from_ymd_opt(gy, gm, gd).ok_or_else(|| {
        YfError::InvalidData(format!("invalid Jalali→Gregorian: {year}/{month}/{day}"))
    })?;
    // Day 31 in Mehr..Esfand (or 30 Esfand in a common year) silently rolls over.
    if gregorian_to_jalali(date.year(), date.month(), date.day()) != (year, month, day) {
        return Err(YfError::InvalidData(format!(
            "invalid Jalali date: {year}/{month}/{day}"
        )));
    }
    Ok(date)
}

/// Parse a date string: Gregorian if year ≥ 1700, else Jalali; also accepts `dEven`.
///
/// # Errors
/// Returns [`YfError::InvalidParams`] for unrecognized formats.
pub fn parse_date(value: &str) -> Result<NaiveDate, YfError> {
    let text = fa_digits(value.trim());
    if text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()) {
        let deven: i64 = text
            .parse()
            .map_err(|_| YfError::InvalidParams(format!("unrecognised date: {value}")))?;
        return deven_to_date(deven);
    }
    let parts: Vec<_> = text.split(['-', '/']).collect();
    if parts.len() != 3 {
        return Err(YfError::InvalidParams(format!(
            "unrecognised date: {value}"
        )));
    }
    let year: i32 = parts[0]
        .parse()
        .map_err(|_| YfError::InvalidParams(format!("unrecognised date: {value}")))?;
    let month: u32 = parts[1]
        .parse()
        .map_err(|_| YfError::InvalidParams(format!("unrecognised date: {value}")))?;
    let day: u32 = parts[2]
        .parse()
        .map_err(|_| YfError::InvalidParams(format!("unrecognised date: {value}")))?;
    if year < 1700 {
        jalali_to_gregorian(year, month, day)
    } else {
        NaiveDate::from_ymd_opt(year, month, day)
            .ok_or_else(|| YfError::InvalidParams(format!("unrecognised date: {value}")))
    }
}

/// Map Persian / Arabic digits to ASCII.
#[must_use]
pub fn fa_digits(input: &str) -> String {
    input
        .chars()
        .map(|ch| match ch {
            '۰'..='۹' => char::from(b'0' + u8::try_from(ch as u32 - '۰' as u32).unwrap_or(0)),
            '٠'..='٩' => char::from(b'0' + u8::try_from(ch as u32 - '٠' as u32).unwrap_or(0)),
            other => other,
        })
        .collect()
}

/// Start date for a relative period token, respecting calendar preference for `ytd`.
///
/// Returns `None` for `max` (unbounded).
///
/// # Errors
/// Returns [`YfError::InvalidParams`] for unknown period tokens.
pub fn period_start(
    period: &str,
    today: NaiveDate,
    calendar: CalendarPref,
) -> Result<Option<NaiveDate>, YfError> {
    let key = period.trim().to_ascii_lowercase();
    match key.as_str() {
        "max" => Ok(None),
        "ytd" => match calendar {
            CalendarPref::Gregorian => Ok(Some(
                NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today),
            )),
            CalendarPref::Jalali => {
                let (jy, _, _) = gregorian_to_jalali(today.year(), today.month(), today.day());
                Ok(Some(jalali_to_gregorian(jy, 1, 1)?))
            }
        },
        "1d" => Ok(Some(today - chrono::Duration::days(1))),
        "5d" => Ok(Some(today - chrono::Duration::days(5))),
        "1mo" => Ok(Some(today - chrono::Duration::days(31))),
        "3mo" => Ok(Some(today - chrono::Duration::days(92))),
        "6mo" => Ok(Some(today - chrono::Duration::days(183))),
        "1y" => Ok(Some(today - chrono::Duration::days(366))),
        "2y" => Ok(Some(today - chrono::Duration::days(731))),
        "5y" => Ok(Some(today - chrono::Duration::days(1827))),
        "10y" => Ok(Some(today - chrono::Duration::days(3653))),
        other => Err(YfError::InvalidParams(format!(
            "unsupported period: {other}"
        ))),
    }
}

/// Jalali → Gregorian (year, month, day). Algorithm from jalaali-js / jdatetime.
#[must_use]
pub fn jalali_to_gregorian_parts(jy: i32, jm: u32, jd: u32) -> (i32, u32, u32) {
    let jy = i64::from(jy) - 979;
    let jm = i64::from(jm) - 1;
    let jd = i64::from(jd) - 1;
    let mut j_day_no = 365 * jy + jy / 33 * 8 + (jy % 33 + 3) / 4;
    for i in 0..jm {
        j_day_no += if i < 6 { 31 } else { 30 };
    }
    j_day_no += jd;

    let mut g_day_no = j_day_no + 79;

    let gy = 1600 + 400 * (g_day_no / 146_097);
    g_day_no %= 146_097;

    let mut leap = true;
    let (gy, mut g_day_no) = if g_day_no >= 36_525 {
        let g_day_no = g_day_no - 1;
        let gy = gy + 100 * (g_day_no / 36_524);
        let g_day_no = g_day_no % 36_524;
        if g_day_no >= 365 {
            (gy, g_day_no + 1)
        } else {
            leap = false;
            (gy, g_day_no)
        }
    } else {
        (gy, g_day_no)
    };

    let gy = gy + 4 * (g_day_no / 1461);
    g_day_no %= 1461;

    let (gy, g_day_no) = if g_day_no >= 366 {
        leap = false;
        let g_day_no = g_day_no - 1;
        (gy + g_day_no / 365, g_day_no % 365)
    } else {
        (gy, g_day_no)
    };

    let sal_a: [i64; 13] = if leap {
        [0, 31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    let mut gm = 0i64;
    let mut remaining = g_day_no;
    while gm < 13 && remaining >= sal_a[usize::try_from(gm).unwrap_or(0)] {
        remaining -= sal_a[usize::try_from(gm).unwrap_or(0)];
        gm += 1;
    }
    (
        i32::try_from(gy).unwrap_or(0),
        u32::try_from(gm).unwrap_or(0),
        u32::try_from(remaining + 1).unwrap_or(1),
    )
}

/// Gregorian → Jalali (year, month, day). Algorithm from jalaali-js / jdatetime.
#[must_use]
pub fn gregorian_to_jalali(gy: i32, gm: u32, gd: u32) -> (i32, u32, u32) {
    const G_D_M: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let (mut jy, gy) = if gy > 1600 {
        (979i64, i64::from(gy) - 1600)
    } else {
        (0i64, i64::from(gy) - 621)
    };
    let gm = i64::from(gm);
    let gd = i64::from(gd);
    let gy2 = if gm > 2 { gy + 1 } else { gy };
    let mut days = 365 * gy + (gy2 + 3) / 4 - (gy2 + 99) / 100 + (gy2 + 399) / 400 - 80
        + gd
        + G_D_M[usize::try_from(gm - 1).unwrap_or(0)];
    jy += 33 * (days / 12_053);
    days %= 12_053;
    jy += 4 * (days / 1461);
    days %= 1461;
    if days > 365 {
        jy += (days - 1) / 365;
        days = (days - 1) % 365;
    }
    let (jm, jd) = if days < 186 {
        (1 + days / 31, 1 + days % 31)
    } else {
        (7 + (days - 186) / 30, 1 + (days - 186) % 30)
    };
    (
        i32::try_from(jy).unwrap_or(0),
        u32::try_from(jm).unwrap_or(1),
        u32::try_from(jd).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deven_roundtrip() {
        let d = deven_to_date(20_240_315).unwrap();
        assert_eq!(date_to_deven(d), 20_240_315);
    }

    #[test]
    fn jalali_known_epoch() {
        // 2024-03-20 == 1403-01-01
        let (jy, jm, jd) = gregorian_to_jalali(2024, 3, 20);
        assert_eq!((jy, jm, jd), (1403, 1, 1));
        let back = jalali_to_gregorian(1403, 1, 1).unwrap();
        assert_eq!(back, NaiveDate::from_ymd_opt(2024, 3, 20).unwrap());
    }

    #[test]
    fn ytd_jalali_starts_farvardin() {
        let today = NaiveDate::from_ymd_opt(2024, 6, 1).unwrap();
        let start = period_start("ytd", today, CalendarPref::Jalali)
            .unwrap()
            .unwrap();
        assert_eq!(start, NaiveDate::from_ymd_opt(2024, 3, 20).unwrap());
    }

    #[test]
    fn jalali_rejects_impossible_days() {
        assert!(jalali_to_gregorian(1403, 7, 31).is_err());
        assert_eq!(
            jalali_to_gregorian(1403, 12, 30).unwrap(),
            NaiveDate::from_ymd_opt(2025, 3, 20).unwrap()
        );
        assert!(jalali_to_gregorian(1404, 12, 30).is_err());
    }

    #[test]
    fn parse_date_accepts_jalali_and_deven() {
        assert_eq!(
            parse_date("۱۴۰۳/۰۱/۰۱").unwrap(),
            NaiveDate::from_ymd_opt(2024, 3, 20).unwrap()
        );
        assert_eq!(
            parse_date("20260920").unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 20).unwrap()
        );
        assert_eq!(
            parse_date("2026-09-20").unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 20).unwrap()
        );
    }

    #[test]
    fn fa_digits_convert() {
        assert_eq!(fa_digits("۱۴۰۳/۰۱/۰۱"), "1403/01/01");
    }
}
