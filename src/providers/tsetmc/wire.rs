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
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingPriceInfo {
    #[serde(rename = "dEven")]
    pub d_even: Option<i64>,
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
