//! Numeric helpers for mapping provider floats into `paft` money types.

use paft::money::{Currency, Price, PriceAmount, QuantityAmount};
use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};

use crate::core::YfError;
use crate::core::prefs::DisplayCurrency;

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

/// Convert a non-negative, integral provider count (shares, trades, orders) into `u64`.
///
/// Returns `None` for negative, fractional, or non-finite inputs.
#[must_use]
pub fn u64_from_f64(value: f64) -> Option<u64> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
        return None;
    }
    decimal_from_f64(value)?.to_u64()
}

/// Parse currency code used by Iranian market providers.
///
/// # Errors
/// Returns [`YfError::InvalidData`] when the code is empty or invalid.
pub fn currency_from_code(code: &str) -> Result<Currency, YfError> {
    Currency::try_from_str(code).map_err(|err| YfError::InvalidData(err.to_string()))
}

/// IRR (Rial) currency used by TSETMC.
///
/// # Errors
/// Propagates currency parse failures (should not happen for `IRR`).
pub fn irr() -> Result<Currency, YfError> {
    currency_from_code("IRR")
}

/// ISO 4217 `XXX` ("no currency"), used to tag dimensionless series.
///
/// Market indices and CPI levels are points, not money, but `paft` candles carry a
/// mandatory currency; `XXX` states explicitly that no currency is involved.
///
/// # Errors
/// Propagates currency parse failures (should not happen for `XXX`).
pub fn no_currency() -> Result<Currency, YfError> {
    currency_from_code("XXX")
}

/// Scale a Rial wire amount into the display unit using decimal arithmetic.
///
/// `IRT` divides by ten exactly (no binary floating-point rounding).
#[must_use]
pub fn decimal_from_rial(amount_rial: f64, display: DisplayCurrency) -> Option<Decimal> {
    let decimal = decimal_from_f64(amount_rial)?;
    Some(match display {
        DisplayCurrency::Irr => decimal,
        DisplayCurrency::Irt => (decimal / Decimal::TEN).normalize(),
    })
}

/// Scale a Rial price into a [`PriceAmount`] for the display unit.
#[must_use]
pub fn price_amount_from_rial(amount_rial: f64, display: DisplayCurrency) -> Option<PriceAmount> {
    decimal_from_rial(amount_rial, display).map(PriceAmount::new)
}

/// Scale a Rial wire amount into a currency-tagged [`Price`] for the display unit.
///
/// Returns `Ok(None)` for non-finite inputs.
///
/// # Errors
/// Propagates currency resolution failures.
pub fn price_from_rial(
    amount_rial: f64,
    display: DisplayCurrency,
) -> Result<Option<Price>, YfError> {
    let Some(amount) = decimal_from_rial(amount_rial, display) else {
        return Ok(None);
    };
    Ok(Some(Price::new(amount, display.to_currency()?)))
}

/// Resolve builder override or client default into a [`DisplayCurrency`].
///
/// # Errors
/// Returns [`YfError::InvalidParams`] for unrecognized currencies.
pub fn resolve_display_currency(
    override_currency: Option<&Currency>,
    client_default: DisplayCurrency,
) -> Result<DisplayCurrency, YfError> {
    override_currency.map_or(Ok(client_default), DisplayCurrency::from_currency)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn irt_divides_exactly_by_ten() {
        let d = decimal_from_rial(3210.0, DisplayCurrency::Irt).unwrap();
        assert_eq!(d, Decimal::from(321));
        let d = decimal_from_rial(3215.0, DisplayCurrency::Irt).unwrap();
        assert_eq!(d.to_string(), "321.5");
    }

    #[test]
    fn irr_is_identity() {
        let d = decimal_from_rial(3210.0, DisplayCurrency::Irr).unwrap();
        assert_eq!(d, Decimal::from(3210));
    }

    #[test]
    fn display_currency_codes() {
        assert_eq!(DisplayCurrency::Irt.to_currency().unwrap().code(), "IRT");
        assert_eq!(DisplayCurrency::Irr.to_currency().unwrap().code(), "IRR");
        assert_eq!(no_currency().unwrap().code(), "XXX");
    }

    #[test]
    fn u64_rejects_fractional_and_negative() {
        assert_eq!(u64_from_f64(5_563_296_448.0), Some(5_563_296_448));
        assert_eq!(u64_from_f64(-1.0), None);
        assert_eq!(u64_from_f64(1.5), None);
    }

    #[test]
    fn resolve_override_wins() {
        let irt = DisplayCurrency::Irt.to_currency().unwrap();
        assert_eq!(
            resolve_display_currency(Some(&irt), DisplayCurrency::Irr).unwrap(),
            DisplayCurrency::Irt
        );
        assert_eq!(
            resolve_display_currency(None, DisplayCurrency::Irt).unwrap(),
            DisplayCurrency::Irt
        );
    }
}
