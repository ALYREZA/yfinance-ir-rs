//! Typed errors for Iranian market data access.

use std::error::Error;
use std::fmt;

use paft::money::MoneyError;

/// Error type returned by this crate.
#[derive(Debug)]
#[non_exhaustive]
pub enum YfError {
    /// Underlying HTTP client failure (message is redacted of credentials).
    Http(String),
    /// JSON serialization or deserialization failure.
    Json(String),
    /// URL parse failure.
    Url(String),
    /// Symbol or resource was not found.
    NotFound(String),
    /// Provider rate-limited the request (HTTP 429).
    RateLimited {
        /// Request URL (host + path).
        url: String,
    },
    /// Provider returned a 5xx response.
    ServerError {
        /// HTTP status.
        status: u16,
        /// Request URL.
        url: String,
    },
    /// Unexpected non-success HTTP status.
    Status {
        /// HTTP status.
        status: u16,
        /// Request URL.
        url: String,
    },
    /// WAF / geo-block or access-denied page instead of data.
    Blocked(String),
    /// Expected field or payload was missing.
    MissingData(String),
    /// Payload was present but could not be mapped.
    InvalidData(String),
    /// Caller supplied invalid parameters.
    InvalidParams(String),
    /// Requested capability is not supported for this provider or instrument.
    Unsupported(String),
    /// Monetary conversion failure from `paft`.
    Money(MoneyError),
    /// Strict data-quality mode rejected a projection issue.
    DataQuality(String),
}

impl fmt::Display for YfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "http error: {msg}"),
            Self::Json(msg) => write!(f, "json error: {msg}"),
            Self::Url(msg) => write!(f, "url error: {msg}"),
            Self::NotFound(msg) => write!(f, "not found: {msg}"),
            Self::RateLimited { url } => write!(f, "rate limited: {url}"),
            Self::ServerError { status, url } => write!(f, "server error {status}: {url}"),
            Self::Status { status, url } => write!(f, "http status {status}: {url}"),
            Self::Blocked(msg) => write!(f, "blocked: {msg}"),
            Self::MissingData(msg) => write!(f, "missing data: {msg}"),
            Self::InvalidData(msg) => write!(f, "invalid data: {msg}"),
            Self::InvalidParams(msg) => write!(f, "invalid params: {msg}"),
            Self::Unsupported(msg) => write!(f, "unsupported: {msg}"),
            Self::Money(err) => write!(f, "money error: {err}"),
            Self::DataQuality(msg) => write!(f, "data quality: {msg}"),
        }
    }
}

impl Error for YfError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Money(err) => Some(err),
            _ => None,
        }
    }
}

impl From<MoneyError> for YfError {
    fn from(value: MoneyError) -> Self {
        Self::Money(value)
    }
}

impl From<url::ParseError> for YfError {
    fn from(value: url::ParseError) -> Self {
        Self::Url(value.to_string())
    }
}

impl From<serde_json::Error> for YfError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value.to_string())
    }
}

impl From<reqwest::Error> for YfError {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(value.without_url().to_string())
    }
}
