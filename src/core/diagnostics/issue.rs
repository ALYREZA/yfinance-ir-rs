//! Why provider data could not be represented losslessly.

use std::fmt;

/// Why provider data could not be represented losslessly.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionIssue {
    /// A required provider field was absent or null.
    MissingRequiredField {
        /// Field name.
        field: &'static str,
    },
    /// A provider field was present but malformed.
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Additional details.
        details: String,
    },
    /// A present value could not be represented by the target public type.
    ConversionFailed {
        /// Target public type or field.
        target: &'static str,
    },
    /// The provider returned an API or transport-level error that was soft-handled.
    ProviderError {
        /// Error details.
        message: String,
    },
    /// The provider did not return a requested module or feature.
    ProviderUnavailable {
        /// Feature or module name.
        feature: &'static str,
    },
}

impl fmt::Display for ProjectionIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRequiredField { field } => write!(f, "missing required field {field}"),
            Self::InvalidField { field, details } => write!(f, "invalid field {field}: {details}"),
            Self::ConversionFailed { target } => write!(f, "conversion failed for {target}"),
            Self::ProviderError { message } => write!(f, "provider error: {message}"),
            Self::ProviderUnavailable { feature } => {
                write!(f, "provider did not return {feature}")
            }
        }
    }
}
