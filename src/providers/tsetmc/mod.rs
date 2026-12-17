//! TSETMC CDN API wrappers.
//!
//! Paths and envelope keys match `yfinance_ir.sources.tsetmc`.

pub mod wire;

use crate::core::{
    CacheEndpoint, YfClient, YfError, tsetmc_get_json, tsetmc_get_json_cached,
    tsetmc_get_json_fresh, tsetmc_get_json_history, tsetmc_get_text,
};
use wire::{
    BestLimitRow, ClientTypeHistoryRow, ClientTypeRow, ClosingPriceDailyRow, ClosingPriceInfo,
    EtfRow, IndexB1Row, IndexB2Row, InstrumentIdentity, InstrumentInfo, InstrumentSearchRow,
    MsgRow, OptionWatchRow, PreparedDataRow, PriceAdjustRow, ShareChangeRow, ShareholderRow,
    TradeRow,
};

pub async fn search(client: &YfClient, query: &str) -> Result<Vec<InstrumentSearchRow>, YfError> {
    let encoded = urlencoding_lite(query);
    let path = format!("Instrument/GetInstrumentSearch/{encoded}");
    tsetmc_get_json_cached(client, &path, CacheEndpoint::Search).await
}

pub async fn identity(client: &YfClient, ins_code: &str) -> Result<InstrumentIdentity, YfError> {
    let path = format!("Instrument/GetInstrumentIdentity/{ins_code}");
    tsetmc_get_json(client, &path).await
}

/// `Instrument/GetInstrumentInfo/{ins}`; a `null` payload yields an empty [`InstrumentInfo`].
pub async fn instrument_info(client: &YfClient, ins_code: &str) -> Result<InstrumentInfo, YfError> {
    let path = format!("Instrument/GetInstrumentInfo/{ins_code}");
    let payload: Option<InstrumentInfo> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

pub async fn closing_price_daily_list(
    client: &YfClient,
    ins_code: &str,
    top: u32,
) -> Result<Vec<ClosingPriceDailyRow>, YfError> {
    let path = format!("ClosingPrice/GetClosingPriceDailyList/{ins_code}/{top}");
    tsetmc_get_json_history(client, &path).await
}

pub async fn closing_price_info(
    client: &YfClient,
    ins_code: &str,
) -> Result<ClosingPriceInfo, YfError> {
    let path = format!("ClosingPrice/GetClosingPriceInfo/{ins_code}");
    tsetmc_get_json(client, &path).await
}

/// `BestLimits/{ins}` order-book levels.
pub async fn best_limits(client: &YfClient, ins_code: &str) -> Result<Vec<BestLimitRow>, YfError> {
    let path = format!("BestLimits/{ins_code}");
    let payload: Option<Vec<BestLimitRow>> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `ClientType/GetClientType/{ins}/1/0` (volumes and counts only, no values).
pub async fn client_type(client: &YfClient, ins_code: &str) -> Result<ClientTypeRow, YfError> {
    let path = format!("ClientType/GetClientType/{ins_code}/1/0");
    let payload: Option<ClientTypeRow> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// Legacy semicolon-separated client-type history (13 comma-separated fields per row).
///
/// Fetched from `old.tsetmc.com/tsev2/data/clienttype.aspx?i={ins}` via
/// [`tsetmc_get_text`]. The absolute URL is passed so the helper does not need to know
/// which TSETMC host is targeted.
pub async fn client_type_history_txt(client: &YfClient, ins_code: &str) -> Result<String, YfError> {
    let url = client
        .tsetmc_old_base()
        .join(&format!("tsev2/data/clienttype.aspx?i={ins_code}"))?;
    tsetmc_get_text(client, url.as_str()).await
}

/// Parse the legacy client-type text feed. Rows that do not have exactly 13 numeric fields
/// are skipped (as in Python `Ticker.client_type_history`). Result is sorted by `dEven`.
#[must_use]
pub fn parse_client_type_history(text: &str) -> Vec<ClientTypeHistoryRow> {
    let mut rows: Vec<ClientTypeHistoryRow> = text
        .split(';')
        .filter_map(|chunk| {
            let fields: Vec<&str> = chunk.trim().split(',').collect();
            if fields.len() != 13 {
                return None;
            }
            let d_even = fields[0].trim().parse::<i64>().ok()?;
            let n: Vec<f64> = fields[1..]
                .iter()
                .map(|f| f.trim().parse::<f64>().ok())
                .collect::<Option<Vec<_>>>()?;
            Some(ClientTypeHistoryRow {
                d_even,
                individual_buy_count: n[0],
                institutional_buy_count: n[1],
                individual_sell_count: n[2],
                institutional_sell_count: n[3],
                individual_buy_volume: n[4],
                institutional_buy_volume: n[5],
                individual_sell_volume: n[6],
                institutional_sell_volume: n[7],
                individual_buy_value: n[8],
                institutional_buy_value: n[9],
                individual_sell_value: n[10],
                institutional_sell_value: n[11],
            })
        })
        .collect();
    rows.sort_by_key(|r| r.d_even);
    rows
}

/// Fetch and parse the legacy client-type history feed.
pub async fn client_type_history(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<ClientTypeHistoryRow>, YfError> {
    let text = client_type_history_txt(client, ins_code).await?;
    Ok(parse_client_type_history(&text))
}

pub async fn price_adjust_list(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<PriceAdjustRow>, YfError> {
    let path = format!("ClosingPrice/GetPriceAdjustList/{ins_code}");
    tsetmc_get_json_history(client, &path).await
}

pub async fn share_change(
    client: &YfClient,
    ins_code: &str,
) -> Result<Vec<ShareChangeRow>, YfError> {
    let path = format!("Instrument/GetInstrumentShareChange/{ins_code}");
    tsetmc_get_json_history(client, &path).await
}

/// `Shareholder/{ins}/{dEven}`.
pub async fn shareholders(
    client: &YfClient,
    ins_code: &str,
    deven: i64,
) -> Result<Vec<ShareholderRow>, YfError> {
    let path = format!("Shareholder/{ins_code}/{deven}");
    let payload: Option<Vec<ShareholderRow>> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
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

/// `Index/GetIndexB1LastAll/All/{flow}`; `flow` 1 = بورس, 2 = فرابورس.
pub async fn indices_all(client: &YfClient, flow: u8) -> Result<Vec<IndexB1Row>, YfError> {
    let path = format!("Index/GetIndexB1LastAll/All/{flow}");
    let payload: Option<Vec<IndexB1Row>> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `Index/GetIndexB2History/{ins}`.
pub async fn index_history(client: &YfClient, ins_code: &str) -> Result<Vec<IndexB2Row>, YfError> {
    let path = format!("Index/GetIndexB2History/{ins_code}");
    let payload: Option<Vec<IndexB2Row>> = tsetmc_get_json_history(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `Fund/GetETFByInsCode/{ins}`. Answers HTTP 500 for ordinary stocks (surfaced as a
/// [`YfError`] by the transport layer).
pub async fn etf(client: &YfClient, ins_code: &str) -> Result<EtfRow, YfError> {
    let path = format!("Fund/GetETFByInsCode/{ins_code}");
    let payload: Option<EtfRow> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `Trade/GetTradeHistory/{ins}/{dEven}/false`: every trade of the session, cancelled included.
pub async fn trade_history(
    client: &YfClient,
    ins_code: &str,
    deven: i64,
) -> Result<Vec<TradeRow>, YfError> {
    let path = format!("Trade/GetTradeHistory/{ins_code}/{deven}/false");
    let payload: Option<Vec<TradeRow>> = tsetmc_get_json_fresh(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `Trade/GetTrade/{ins}`: every trade of the latest session.
pub async fn trades(client: &YfClient, ins_code: &str) -> Result<Vec<TradeRow>, YfError> {
    let path = format!("Trade/GetTrade/{ins_code}");
    let payload: Option<Vec<TradeRow>> = tsetmc_get_json_fresh(client, &path).await?;
    Ok(payload.unwrap_or_default())
}

/// `Instrument/GetInstrumentOptionMarketWatch/{flow}`; `flow` 0 = both exchanges,
/// 1 = بورس, 2 = فرابورس.
pub async fn option_market_watch(
    client: &YfClient,
    flow: u8,
) -> Result<Vec<OptionWatchRow>, YfError> {
    let path = format!("Instrument/GetInstrumentOptionMarketWatch/{flow}");
    let payload: Option<Vec<OptionWatchRow>> = tsetmc_get_json(client, &path).await?;
    Ok(payload.unwrap_or_default())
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
