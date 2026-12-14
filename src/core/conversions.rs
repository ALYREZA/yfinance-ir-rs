//! Numeric helpers for mapping provider floats into `paft` money types.

use paft::money::{Currency, PriceAmount, QuantityAmount};
use rust_decimal::Decimal;
use rust_decimal::prelude::FromPrimitive;

use crate::core::YfError;

/// Convert a finite `f64` into a [`Decimal`].
#[must_use]
pub fn decimal_from_f64(value: f64) -> Option<Decimal> {
    if !value.is_finite() {
        return None;
    }
    Decimal::from_f64(value)
}

/// Convert a finite `f64` into a contextual [`PriceAmount`].
#[must_use]
pub fn price_amount_from_f64(value: f64) -> Option<PriceAmount> {
    decimal_from_f64(value).map(PriceAmount::new)
}

/// Convert a non-negative volume into a [`QuantityAmount`].
#[must_use]
pub fn quantity_from_f64(value: f64) -> Option<QuantityAmount> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let decimal = decimal_from_f64(value)?;
    QuantityAmount::from_decimal(decimal).ok()
}

/// Parse currency code used by Iranian market providers.
///
/// # Errors
/// Returns [`YfError::InvalidData`] when the code is empty or invalid.
pub fn currency_from_code(code: &str) -> Result<Currency, YfError> {
    Currency::try_from_str(code).map_err(|err| YfError::InvalidData(err.to_string()))
}

/// IRR (Rial) currency used by TSETMC and TGJU.
///
/// # Errors
/// Propagates currency parse failures (should not happen for `IRR`).
pub fn irr() -> Result<Currency, YfError> {
    currency_from_code("IRR")
}
