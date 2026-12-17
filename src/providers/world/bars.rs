//! Shared candle rows and the `paft` history they become.

use std::fmt::Write;

use chrono::{DateTime, Utc};
use paft::market::responses::history::{
    Candle, HistoryMeta, HistoryResponse, Ohlc, OhlcPriceBasis,
};
use serde_json::Value;

use crate::core::{YfError, currency_from_code, price_amount_from_f64, quantity_from_f64};
use crate::history::Window;

/// One OHLCV bar. `volume` is absent when the venue did not publish one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bar {
    pub ts_ms: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

pub(super) fn span(window: Window, now: DateTime<Utc>) -> (i64, i64) {
    let end = window
        .instants
        .map_or_else(|| now.timestamp_millis(), |(_, end)| end.timestamp_millis());
    let start = if let Some((start, _)) = window.instants {
        start.timestamp_millis()
    } else if let Some(day) = window.start {
        day_millis(day).unwrap_or(end)
    } else {
        end.saturating_sub(366 * 86_400_000)
    };
    (start, end.max(start))
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "bar timestamps are whole milliseconds"
)]
pub(super) const fn whole(ts: f64) -> Option<i64> {
    if !ts.is_finite() {
        return None;
    }
    Some(ts.round() as i64)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "bar timestamps are whole milliseconds"
)]
fn millis(ts: f64, seconds: bool) -> Option<i64> {
    let ms = if seconds { ts * 1000.0 } else { ts };
    if !ms.is_finite() {
        return None;
    }
    Some(ms.round() as i64)
}

fn day_millis(day: chrono::NaiveDate) -> Option<i64> {
    day.and_hms_opt(0, 0, 0)
        .map(|time| time.and_utc().timestamp_millis())
}

pub(super) fn history(
    bars: &[Bar],
    currency: &str,
    start: i64,
    end: i64,
) -> Result<HistoryResponse, YfError> {
    let currency = currency_from_code(currency)?;
    let mut candles = Vec::new();
    for bar in bars {
        if bar.ts_ms < start || bar.ts_ms >= end {
            continue;
        }
        let Some(ts) = DateTime::<Utc>::from_timestamp_millis(bar.ts_ms) else {
            continue;
        };
        let (Some(open), Some(high), Some(low), Some(close)) = (
            price_amount_from_f64(bar.open),
            price_amount_from_f64(bar.high),
            price_amount_from_f64(bar.low),
            price_amount_from_f64(bar.close),
        ) else {
            continue;
        };
        candles.push(Candle {
            ts,
            currency: currency.clone(),
            ohlc: Ohlc::new(open, high, low, close.clone()),
            close_unadj: Some(close),
            volume: bar.volume.and_then(quantity_from_f64),
            provider: (),
        });
    }
    candles.sort_by_key(|candle| candle.ts);
    candles.dedup_by_key(|candle| candle.ts);
    Ok(HistoryResponse {
        candles,
        actions: Vec::new(),
        price_basis: OhlcPriceBasis::raw(),
        meta: Some(HistoryMeta {
            timezone: Some(chrono_tz::UTC),
            utc_offset_seconds: Some(0),
        }),
        provider: (),
    })
}

pub(super) fn num(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    };
    parsed.filter(|value| value.is_finite())
}

pub(super) fn seg(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                out.push(char::from(byte));
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// How a kline row lays out its columns.
#[derive(Clone, Copy)]
pub(super) enum Layout {
    /// `[ts, open, high, low, close, volume]`.
    Ohlcv { seconds: bool },
    /// Coinbase `[time, low, high, open, close, volume]`, time in seconds.
    Coinbase,
    /// `KuCoin` `[time, open, close, high, low, volume]`, time in seconds.
    Kucoin,
    /// Gate.io `[time, quote volume, close, high, low, open, base volume]`, time in seconds.
    Gate,
}

pub(super) fn parse_row(values: &[Value], layout: Layout) -> Option<Bar> {
    let at = |index: usize| values.get(index).and_then(num);
    let (ts, open, high, low, close, volume, seconds) = match layout {
        Layout::Ohlcv { seconds } => (at(0)?, at(1)?, at(2)?, at(3)?, at(4)?, at(5), seconds),
        Layout::Coinbase => (at(0)?, at(3)?, at(2)?, at(1)?, at(4)?, at(5), true),
        Layout::Kucoin => (at(0)?, at(1)?, at(3)?, at(4)?, at(2)?, at(5), true),
        Layout::Gate => (at(0)?, at(5)?, at(3)?, at(4)?, at(2)?, at(6), true),
    };
    let ts_ms = millis(ts, seconds)?;
    Some(Bar {
        ts_ms,
        open,
        high,
        low,
        close,
        volume,
    })
}

pub(super) fn rows_in(value: &Value, pointer: &str, layout: Layout) -> Result<Vec<Bar>, YfError> {
    let node = if pointer.is_empty() {
        value
    } else {
        value.pointer(pointer).ok_or_else(|| {
            YfError::InvalidData(format!("missing {pointer} in the candle response"))
        })?
    };
    let list = node
        .as_array()
        .ok_or_else(|| YfError::InvalidData("candle response was not an array of rows".into()))?;
    Ok(list
        .iter()
        .filter_map(|item| item.as_array().and_then(|cells| parse_row(cells, layout)))
        .collect())
}
