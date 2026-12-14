//! Core client, transport, errors, and conversions.

mod client;
mod conversions;
mod error;
mod net;
mod retry;

pub use client::{YfClient, YfClientBuilder};
pub use conversions::{
    currency_from_code, decimal_from_f64, irr, price_amount_from_f64, quantity_from_f64,
};
pub use error::YfError;
pub use retry::{Backoff, RetryConfig};

pub(crate) use net::tsetmc_get_json;
