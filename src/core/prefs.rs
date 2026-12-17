//! Client-wide display preferences for currency and calendar.

use paft::money::Currency;

use crate::core::{YfError, currency_from_code};

/// Preferred unit for monetary display and candle tagging.
///
/// Provider wire data is always Rial (`IRR`). Selecting [`DisplayCurrency::Irt`]
/// scales amounts by ÷10 and tags them as Toman (`IRT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum DisplayCurrency {
    /// Iranian Rial (ISO `IRR`). Default.
    #[default]
    Irr,
    /// Iranian Toman (`Currency::other("IRT")`); 1 IRT = 10 IRR.
    Irt,
}

impl DisplayCurrency {
    /// Resolve to a `paft` [`Currency`].
    ///
    /// # Errors
    /// Propagates currency parse failures.
    pub fn to_currency(self) -> Result<Currency, YfError> {
        match self {
            Self::Irr => currency_from_code("IRR"),
            Self::Irt => {
                Currency::other("IRT").map_err(|err| YfError::InvalidData(err.to_string()))
            }
        }
    }

    /// Scale factor applied to Rial wire amounts for this display unit.
    #[must_use]
    pub const fn scale_from_rial(self) -> f64 {
        match self {
            Self::Irr => 1.0,
            Self::Irt => 0.1,
        }
    }

    /// Parse from a currency code (`IRR` / `IRT` / `RLS`).
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] for unknown codes.
    pub fn from_code(code: &str) -> Result<Self, YfError> {
        match code.trim().to_ascii_uppercase().as_str() {
            "IRR" | "RLS" => Ok(Self::Irr),
            "IRT" => Ok(Self::Irt),
            other => Err(YfError::InvalidParams(format!(
                "unsupported display currency: {other}"
            ))),
        }
    }

    /// Map a `paft` currency into a display preference when recognized.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] for unrecognized currencies.
    pub fn from_currency(currency: &Currency) -> Result<Self, YfError> {
        Self::from_code(currency.code())
    }
}

/// Calendar preference for period windows and Jalali input helpers.
///
/// Candle timestamps remain Gregorian [`chrono::DateTime<Utc>`] regardless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CalendarPref {
    /// Gregorian calendar (default). `ytd` starts at 1 January.
    #[default]
    Gregorian,
    /// Jalali calendar. `ytd` starts at 1 Farvardin; Jalali string inputs accepted.
    Jalali,
}

/// Crypto exchange used for `BTC-IRT`-style pairs (Python `crypto_exchange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CryptoExchange {
    /// Nobitex (`apiv2.nobitex.ir`). Default.
    #[default]
    Nobitex,
    /// Wallex (`api.wallex.ir`).
    Wallex,
}

impl CryptoExchange {
    /// Public REST base URL for this exchange.
    #[must_use]
    pub const fn default_base(self) -> &'static str {
        match self {
            Self::Nobitex => "https://apiv2.nobitex.ir",
            Self::Wallex => "https://api.wallex.ir",
        }
    }

    /// UDF history path under the public base.
    #[must_use]
    pub const fn udf_path(self) -> &'static str {
        match self {
            Self::Nobitex => "market/udf/history",
            Self::Wallex => "v1/udf/history",
        }
    }

    /// UDF suffix used for Toman / Rial quotes (`IRT` vs `TMN`).
    #[must_use]
    pub const fn rial_udf_suffix(self) -> &'static str {
        match self {
            Self::Nobitex => "IRT",
            Self::Wallex => "TMN",
        }
    }

    /// Exchange id string (Python / info `exchange` key).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Nobitex => "nobitex",
            Self::Wallex => "wallex",
        }
    }

    /// Parse from a short id (`nobitex` / `wallex`).
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] for unknown ids.
    pub fn from_id(id: &str) -> Result<Self, YfError> {
        match id.trim().to_ascii_lowercase().as_str() {
            "nobitex" => Ok(Self::Nobitex),
            "wallex" => Ok(Self::Wallex),
            other => Err(YfError::InvalidParams(format!(
                "unsupported crypto exchange: {other}"
            ))),
        }
    }
}
