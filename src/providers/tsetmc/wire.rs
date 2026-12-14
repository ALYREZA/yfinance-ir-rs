//! Serde wire types for TSETMC JSON envelopes (payload after unwrap).

#![allow(dead_code)]

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentSearchRow {
    pub ins_code: String,
    #[serde(rename = "lVal18AFC")]
    pub l_val18_afc: Option<String>,
    #[serde(rename = "lVal30")]
    pub l_val30: Option<String>,
    pub flow: Option<i32>,
    #[serde(rename = "cIsin")]
    pub c_isin: Option<String>,
    #[serde(rename = "cgrValCot")]
    pub cgr_val_cot: Option<String>,
    #[serde(rename = "cgrValCotTitle")]
    pub cgr_val_cot_title: Option<String>,
    #[serde(rename = "flowTitle")]
    pub flow_title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentIdentity {
    #[serde(rename = "lVal18AFC")]
    pub l_val18_afc: Option<String>,
    #[serde(rename = "lVal30")]
    pub l_val30: Option<String>,
    #[serde(rename = "cIsin")]
    pub c_isin: Option<String>,
    pub flow: Option<i32>,
    #[serde(rename = "cgrValCot")]
    pub cgr_val_cot: Option<String>,
    #[serde(rename = "cgrValCotTitle")]
    pub cgr_val_cot_title: Option<String>,
    pub ins_code: Option<serde_json::Value>,
    #[serde(rename = "flowTitle")]
    pub flow_title: Option<String>,
    pub sector: Option<SectorBlock>,
    #[serde(rename = "subSector")]
    pub sub_sector: Option<SubSectorBlock>,
}

/// `sector` block of identity / info payloads.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SectorBlock {
    #[serde(rename = "cSecVal")]
    pub c_sec_val: Option<String>,
    #[serde(rename = "lSecVal")]
    pub l_sec_val: Option<String>,
}

/// `subSector` block of the identity payload.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SubSectorBlock {
    #[serde(rename = "cSoSecVal")]
    pub c_so_sec_val: Option<i64>,
    #[serde(rename = "lSoSecVal")]
    pub l_so_sec_val: Option<String>,
}

/// Deserialize a number that TSETMC sometimes ships as a JSON string (e.g. `estimatedEPS`).
fn lenient_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) => s.trim().replace(',', "").parse::<f64>().ok(),
        _ => None,
    })
}

/// `instrumentState` block of the closing-price info payload.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct InstrumentState {
    #[serde(rename = "cEtaval")]
    pub c_etaval: Option<String>,
    #[serde(rename = "cEtavalTitle")]
    pub c_etaval_title: Option<String>,
}

/// `ClosingPrice/GetClosingPriceInfo/{ins}` payload (all fields optional).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ClosingPriceInfo {
    #[serde(rename = "dEven")]
    pub d_even: Option<i64>,
    #[serde(rename = "hEven")]
    pub h_even: Option<i64>,
    #[serde(rename = "pClosing")]
    pub p_closing: Option<f64>,
    #[serde(rename = "pDrCotVal")]
    pub p_dr_cot_val: Option<f64>,
    #[serde(rename = "priceYesterday")]
    pub price_yesterday: Option<f64>,
    #[serde(rename = "priceFirst")]
    pub price_first: Option<f64>,
    #[serde(rename = "priceMax")]
    pub price_max: Option<f64>,
    #[serde(rename = "priceMin")]
    pub price_min: Option<f64>,
    #[serde(rename = "qTotTran5J")]
    pub q_tot_tran5_j: Option<f64>,
    #[serde(rename = "zTotTran")]
    pub z_tot_tran: Option<f64>,
    #[serde(rename = "qTotCap")]
    pub q_tot_cap: Option<f64>,
    #[serde(rename = "instrumentState")]
    pub instrument_state: Option<InstrumentState>,
}

/// `eps` block of the instrument-info payload.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EpsBlock {
    #[serde(rename = "epsValue", default, deserialize_with = "lenient_f64")]
    pub eps_value: Option<f64>,
    #[serde(rename = "estimatedEPS", default, deserialize_with = "lenient_f64")]
    pub estimated_eps: Option<f64>,
    #[serde(rename = "sectorPE", default, deserialize_with = "lenient_f64")]
    pub sector_pe: Option<f64>,
    #[serde(default, deserialize_with = "lenient_f64")]
    pub psr: Option<f64>,
}

/// `Instrument/GetInstrumentInfo/{ins}` payload.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct InstrumentInfo {
    pub eps: Option<EpsBlock>,
    #[serde(rename = "zTitad")]
    pub z_titad: Option<f64>,
    #[serde(rename = "baseVol")]
    pub base_vol: Option<f64>,
    #[serde(rename = "qTotTran5JAvg")]
    pub q_tot_tran5_j_avg: Option<f64>,
    #[serde(rename = "minYear")]
    pub min_year: Option<f64>,
    #[serde(rename = "maxYear")]
    pub max_year: Option<f64>,
    #[serde(rename = "underSupervision")]
    pub under_supervision: Option<i64>,
    #[serde(rename = "flowTitle")]
    pub flow_title: Option<String>,
    #[serde(rename = "lVal30")]
    pub l_val30: Option<String>,
    pub sector: Option<SectorBlock>,
}

/// `BestLimits/{ins}` row (order-book level).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BestLimitRow {
    pub number: Option<i64>,
    #[serde(rename = "zOrdMeDem")]
    pub z_ord_me_dem: Option<i64>,
    #[serde(rename = "qTitMeDem")]
    pub q_tit_me_dem: Option<f64>,
    #[serde(rename = "pMeDem")]
    pub p_me_dem: Option<f64>,
    #[serde(rename = "pMeOf")]
    pub p_me_of: Option<f64>,
    #[serde(rename = "qTitMeOf")]
    pub q_tit_me_of: Option<f64>,
    #[serde(rename = "zOrdMeOf")]
    pub z_ord_me_of: Option<i64>,
}

/// `ClientType/GetClientType/{ins}/1/0` payload (volumes and counts only).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ClientTypeRow {
    #[serde(rename = "buy_CountI")]
    pub buy_count_i: Option<f64>,
    #[serde(rename = "buy_CountN")]
    pub buy_count_n: Option<f64>,
    #[serde(rename = "sell_CountI")]
    pub sell_count_i: Option<f64>,
    #[serde(rename = "sell_CountN")]
    pub sell_count_n: Option<f64>,
    #[serde(rename = "buy_I_Volume")]
    pub buy_i_volume: Option<f64>,
    #[serde(rename = "buy_N_Volume")]
    pub buy_n_volume: Option<f64>,
    #[serde(rename = "sell_I_Volume")]
    pub sell_i_volume: Option<f64>,
    #[serde(rename = "sell_N_Volume")]
    pub sell_n_volume: Option<f64>,
}

/// `Shareholder/{ins}/{dEven}` row.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShareholderRow {
    #[serde(rename = "shareHolderName")]
    pub share_holder_name: Option<String>,
    #[serde(rename = "numberOfShares")]
    pub number_of_shares: Option<f64>,
    #[serde(rename = "perOfShares")]
    pub per_of_shares: Option<f64>,
    #[serde(rename = "changeAmount")]
    pub change_amount: Option<f64>,
}

/// `Index/GetIndexB1LastAll/All/{flow}` row.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct IndexB1Row {
    #[serde(rename = "insCode")]
    pub ins_code: Option<serde_json::Value>,
    #[serde(rename = "lVal30")]
    pub l_val30: Option<String>,
    #[serde(rename = "xDrNivJIdx004")]
    pub x_dr_niv_j_idx004: Option<f64>,
    #[serde(rename = "xPhNivJIdx004")]
    pub x_ph_niv_j_idx004: Option<f64>,
    #[serde(rename = "xPbNivJIdx004")]
    pub x_pb_niv_j_idx004: Option<f64>,
    #[serde(rename = "xVarIdxJRfV")]
    pub x_var_idx_j_rf_v: Option<f64>,
    #[serde(rename = "indexChange")]
    pub index_change: Option<f64>,
}

/// `Index/GetIndexB2History/{ins}` row.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct IndexB2Row {
    #[serde(rename = "dEven")]
    pub d_even: Option<i64>,
    #[serde(rename = "xNivInuClMresIbs")]
    pub x_niv_inu_cl_mres_ibs: Option<f64>,
    #[serde(rename = "xNivInuPbMresIbs")]
    pub x_niv_inu_pb_mres_ibs: Option<f64>,
    #[serde(rename = "xNivInuPhMresIbs")]
    pub x_niv_inu_ph_mres_ibs: Option<f64>,
}

/// `Fund/GetETFByInsCode/{ins}` payload (lowercase `deven`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EtfRow {
    #[serde(rename = "deven")]
    pub deven: Option<i64>,
    #[serde(rename = "pRedTran")]
    pub p_red_tran: Option<f64>,
    #[serde(rename = "pSubTran")]
    pub p_sub_tran: Option<f64>,
}

/// One parsed row of the legacy `clienttype.aspx` text feed (13 comma-separated fields).
///
/// Field order matches `_CLIENT_TYPE_COLUMNS` in the Python reference, preceded by `dEven`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClientTypeHistoryRow {
    pub d_even: i64,
    pub individual_buy_count: f64,
    pub institutional_buy_count: f64,
    pub individual_sell_count: f64,
    pub institutional_sell_count: f64,
    pub individual_buy_volume: f64,
    pub institutional_buy_volume: f64,
    pub individual_sell_volume: f64,
    pub institutional_sell_volume: f64,
    pub individual_buy_value: f64,
    pub institutional_buy_value: f64,
    pub individual_sell_value: f64,
    pub institutional_sell_value: f64,
}

/// `Trade/GetTradeHistory` / `Trade/GetTrade` row.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TradeRow {
    #[serde(rename = "nTran")]
    pub n_tran: Option<i64>,
    /// `HHMMSS` on the Tehran clock.
    #[serde(rename = "hEven")]
    pub h_even: Option<i64>,
    #[serde(rename = "qTitTran")]
    pub q_tit_tran: Option<f64>,
    #[serde(rename = "pTran")]
    pub p_tran: Option<f64>,
    pub canceled: Option<i64>,
}

/// `Instrument/GetInstrumentOptionMarketWatch/{flow}` row (one call/put pair).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OptionWatchRow {
    #[serde(rename = "uaInsCode")]
    pub ua_ins_code: Option<String>,
    #[serde(rename = "strikePrice")]
    pub strike_price: Option<f64>,
    #[serde(rename = "beginDate")]
    pub begin_date: Option<String>,
    #[serde(rename = "endDate")]
    pub end_date: Option<String>,
    #[serde(rename = "contractSize")]
    pub contract_size: Option<f64>,
    #[serde(rename = "pDrCotVal_UA")]
    pub p_dr_cot_val_ua: Option<f64>,
    #[serde(rename = "pClosing_UA")]
    pub p_closing_ua: Option<f64>,
    #[serde(rename = "priceYesterday_UA")]
    pub price_yesterday_ua: Option<f64>,

    // Call leg.
    #[serde(rename = "insCode_C")]
    pub ins_code_c: Option<String>,
    #[serde(rename = "lVal18AFC_C")]
    pub l_val18_afc_c: Option<String>,
    #[serde(rename = "pDrCotVal_C")]
    pub p_dr_cot_val_c: Option<f64>,
    #[serde(rename = "pClosing_C")]
    pub p_closing_c: Option<f64>,
    #[serde(rename = "priceYesterday_C")]
    pub price_yesterday_c: Option<f64>,
    #[serde(rename = "pMeDem_C")]
    pub p_me_dem_c: Option<f64>,
    #[serde(rename = "qTitMeDem_C")]
    pub q_tit_me_dem_c: Option<f64>,
    #[serde(rename = "pMeOf_C")]
    pub p_me_of_c: Option<f64>,
    #[serde(rename = "qTitMeOf_C")]
    pub q_tit_me_of_c: Option<f64>,
    #[serde(rename = "qTotTran5J_C")]
    pub q_tot_tran5_j_c: Option<f64>,
    #[serde(rename = "qTotCap_C")]
    pub q_tot_cap_c: Option<f64>,
    #[serde(rename = "zTotTran_C")]
    pub z_tot_tran_c: Option<f64>,
    #[serde(rename = "oP_C")]
    pub o_p_c: Option<f64>,

    // Put leg.
    #[serde(rename = "insCode_P")]
    pub ins_code_p: Option<String>,
    #[serde(rename = "lVal18AFC_P")]
    pub l_val18_afc_p: Option<String>,
    #[serde(rename = "pDrCotVal_P")]
    pub p_dr_cot_val_p: Option<f64>,
    #[serde(rename = "pClosing_P")]
    pub p_closing_p: Option<f64>,
    #[serde(rename = "priceYesterday_P")]
    pub price_yesterday_p: Option<f64>,
    #[serde(rename = "pMeDem_P")]
    pub p_me_dem_p: Option<f64>,
    #[serde(rename = "qTitMeDem_P")]
    pub q_tit_me_dem_p: Option<f64>,
    #[serde(rename = "pMeOf_P")]
    pub p_me_of_p: Option<f64>,
    #[serde(rename = "qTitMeOf_P")]
    pub q_tit_me_of_p: Option<f64>,
    #[serde(rename = "qTotTran5J_P")]
    pub q_tot_tran5_j_p: Option<f64>,
    #[serde(rename = "qTotCap_P")]
    pub q_tot_cap_p: Option<f64>,
    #[serde(rename = "zTotTran_P")]
    pub z_tot_tran_p: Option<f64>,
    #[serde(rename = "oP_P")]
    pub o_p_p: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingPriceDailyRow {
    #[serde(rename = "dEven")]
    pub d_even: i64,
    pub price_first: Option<f64>,
    pub price_max: Option<f64>,
    pub price_min: Option<f64>,
    #[serde(rename = "pClosing")]
    pub p_closing: Option<f64>,
    #[serde(rename = "pDrCotVal")]
    pub p_dr_cot_val: Option<f64>,
    #[serde(rename = "qTotTran5J")]
    pub q_tot_tran5_j: Option<f64>,
    #[serde(rename = "qTotCap")]
    pub q_tot_cap: Option<f64>,
    #[serde(rename = "zTotTran")]
    pub z_tot_tran: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceAdjustRow {
    #[serde(rename = "dEven")]
    pub d_even: i64,
    #[serde(rename = "pClosing")]
    pub p_closing: Option<f64>,
    #[serde(rename = "pClosingNotAdjusted")]
    pub p_closing_not_adjusted: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareChangeRow {
    #[serde(rename = "dEven")]
    pub d_even: i64,
    pub number_of_share_old: Option<f64>,
    pub number_of_share_new: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedDataRow {
    pub id: Option<i64>,
    pub title: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "publishDateTime_Gregorian")]
    pub publish_date_time_gregorian: Option<String>,
    #[serde(rename = "publishDateTime_DEven")]
    pub publish_date_time_d_even: Option<i64>,
    #[serde(rename = "tracingNo")]
    pub tracing_no: Option<serde_json::Value>,
    #[serde(rename = "fileName")]
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MsgRow {
    #[serde(rename = "tseMsgIdn")]
    pub tse_msg_idn: Option<i64>,
    #[serde(rename = "dEven")]
    pub d_even: Option<i64>,
    #[serde(rename = "hEven")]
    pub h_even: Option<i64>,
    #[serde(rename = "tseTitle")]
    pub tse_title: Option<String>,
    #[serde(rename = "tseDesc")]
    pub tse_desc: Option<String>,
}
