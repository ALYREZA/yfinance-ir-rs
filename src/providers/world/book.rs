//! Order books for Binance (spot and USDⓈ-M) and Bybit (spot and linear).

use reqwest::header::HeaderMap;
use rust_decimal::Decimal;

use super::bars::{num, seg};
use super::http::get_value;
use crate::core::{YfClient, YfError, currency_from_code, decimal_from_f64, u64_from_f64};
use crate::market::{OrderBook, OrderBookLevel};
use crate::resolve::{DataSource, ResolvedInstrument};

pub(super) const fn serves(source: DataSource) -> bool {
    matches!(source, DataSource::Binance | DataSource::Bybit)
}

pub(super) async fn fetch(
    client: &YfClient,
    instrument: &ResolvedInstrument,
) -> Result<OrderBook, YfError> {
    let perpetual = instrument.market == "perpetual";
    let (bids, asks) = match instrument.source {
        DataSource::Binance => {
            let host = if perpetual {
                "https://fapi.binance.com/fapi/v1/depth"
            } else {
                "https://api.binance.com/api/v3/depth"
            };
            let url = format!("{host}?symbol={}&limit=20", seg(&instrument.ins_code));
            let value = get_value(client, &url, HeaderMap::new()).await?;
            (side(&value, "bids")?, side(&value, "asks")?)
        }
        DataSource::Bybit => {
            let category = if perpetual { "linear" } else { "spot" };
            let url = format!(
                "https://api.bybit.com/v5/market/orderbook?category={category}&symbol={}&limit=25",
                seg(&instrument.ins_code)
            );
            let value = get_value(client, &url, HeaderMap::new()).await?;
            (side(&value, "/result/b")?, side(&value, "/result/a")?)
        }
        _ => {
            return Err(YfError::Unsupported(format!(
                "order books are published for Binance and Bybit, not {}",
                instrument.source.label()
            )));
        }
    };
    let currency = currency_from_code(super::symbol::currency_of(
        instrument.source,
        &instrument.ins_code,
    ))?;
    let depth = bids.len().max(asks.len());
    let levels = (0..depth)
        .map(|index| {
            let (bid_price, bid_volume) = bids.get(index).copied().unwrap_or((None, None));
            let (ask_price, ask_volume) = asks.get(index).copied().unwrap_or((None, None));
            OrderBookLevel {
                level: u32::try_from(index + 1).unwrap_or(u32::MAX),
                bid_count: None,
                bid_volume,
                bid_price,
                ask_price,
                ask_volume,
                ask_count: None,
            }
        })
        .collect();
    Ok(OrderBook { currency, levels })
}

type BookSide = Vec<(Option<Decimal>, Option<u64>)>;

fn side(value: &serde_json::Value, path: &str) -> Result<BookSide, YfError> {
    let node = if path.starts_with('/') {
        value.pointer(path)
    } else {
        value.get(path)
    };
    let rows = node
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| YfError::InvalidData(format!("order book is missing {path}")))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let row = row.as_array()?;
            let price = row.first().and_then(num).and_then(decimal_from_f64);
            let size = row.get(1).and_then(num).and_then(u64_from_f64);
            Some((price, size))
        })
        .collect())
}
