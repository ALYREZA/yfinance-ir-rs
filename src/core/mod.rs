//! Core client, transport, errors, and conversions.

mod client;
mod conversions;
pub mod dates;
mod error;
mod net;
pub mod prefs;
mod retry;

pub use client::{YfClient, YfClientBuilder};
pub use conversions::{
    currency_from_code, decimal_from_f64, decimal_from_rial, irr, no_currency,
    price_amount_from_f64, price_amount_from_rial, price_from_rial, quantity_from_f64,
    resolve_display_currency, u64_from_f64,
};
pub use dates::{
    date_to_deven, deven_to_date, fa_digits, gregorian_to_jalali, jalali_to_gregorian, parse_date,
    period_start, to_jalali,
};
pub use error::YfError;
pub use prefs::{CalendarPref, CryptoExchange, DisplayCurrency};
pub use retry::{Backoff, RetryConfig};

pub(crate) use net::{
    get_bytes, get_json, get_json_headers, get_text, get_text_with, post_json, tsetmc_get_json,
    tsetmc_get_json_fresh, tsetmc_get_text,
};
