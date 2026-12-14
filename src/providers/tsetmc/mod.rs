//! TSETMC CDN API wrappers.
//!
//! Paths and envelope keys match `yfinance_ir.sources.tsetmc`.

pub(crate) mod wire;

use crate::core::{YfClient, YfError, tsetmc_get_json};
use wire::{
    ClosingPriceDailyRow, ClosingPriceInfo, InstrumentIdentity, InstrumentSearchRow, MsgRow,
    PreparedDataRow, PriceAdjustRow, ShareChangeRow,
};

/// TEDPIX (شاخص کل) instrument code.
#[allow(dead_code)]
pub const TEDPIX_INS_CODE: &str = "32097828799138957";

pub async fn search(client: &YfClient, query: &str) -> Result<Vec<InstrumentSearchRow>, YfError> {
    let encoded = urlencoding_lite(query);
    let path = format!("Instrument/GetInstrumentSearch/{encoded}");
    tsetmc_get_json(client, &path).await
}

pub async fn identity(client: &YfClient, ins_code: &str) -> Result<InstrumentIdentity, YfError> {
    let path = format!("Instrument/GetInstrumentIdentity/{ins_code}");
    tsetmc_get_json(client, &path).await
}

pub async fn closing_price_daily_list(
    client: &YfClient,
    ins_code: &str,
    top: u32,
) -> Result<Vec<ClosingPriceDailyRow>, YfError> {
    let path = format!("ClosingPrice/GetClosingPriceDailyList/{ins_code}/{top}");
    tsetmc_get_json(client, &path).await
}

pub async fn closing_price_info(
    client: &YfClient,
    ins_code: &str,
) -> Result<ClosingPriceInfo, YfError> {
    let path = format!("ClosingPrice/GetClosingPriceInfo/{ins_code}");
    tsetmc_get_json(client, &path).await
}

pub async fn price_adjust_list(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<PriceAdjustRow>, YfError> {
    let path = format!("ClosingPrice/GetPriceAdjustList/{ins_code}");
    tsetmc_get_json(client, &path).await
}

pub async fn share_change(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<ShareChangeRow>, YfError> {
    let path = format!("Instrument/GetInstrumentShareChange/{ins_code}");
    tsetmc_get_json(client, &path).await
}

pub async fn codal_prepared(
    client: &YfClient,
    ins_code: &str,
    top: u32,
) -> Result<Vec<PreparedDataRow>, YfError> {
    let path = format!("Codal/GetPreparedDataByInsCode/{top}/{ins_code}");
    tsetmc_get_json(client, &path).await
}

pub async fn messages(client: &YfClient, ins_code: &str) -> Result<Vec<MsgRow>, YfError> {
    let path = format!("Msg/GetMsgByInsCode/{ins_code}");
    tsetmc_get_json(client, &path).await
}

/// Minimal path-segment encoding for Persian queries (encode non-unreserved bytes).
fn urlencoding_lite(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*b));
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}
