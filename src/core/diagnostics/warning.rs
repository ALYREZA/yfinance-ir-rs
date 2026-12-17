//! Diagnostics warnings emitted while projecting provider data.

use std::fmt;

use super::ProjectionIssue;

/// A warning emitted while projecting provider wire data into public models.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YfWarning {
    /// A provider item was skipped because it could not form a valid public value.
    DroppedItem {
        /// Stable endpoint or mapper name.
        endpoint: &'static str,
        /// Stable item kind, such as `candle` or `quote`.
        item: &'static str,
        /// Provider key, timestamp, symbol, or row identifier when available.
        key: Option<String>,
        /// Why the item was dropped.
        reason: ProjectionIssue,
    },
    /// A requested provider module or feature was unavailable.
    ProviderFeatureUnavailable {
        /// Stable endpoint or mapper name.
        endpoint: &'static str,
        /// Feature or module name.
        feature: &'static str,
        /// Why the feature was unavailable.
        reason: ProjectionIssue,
    },
    /// A provider value was repaired before being returned.
    RepairedData {
        /// Stable endpoint or mapper name.
        endpoint: &'static str,
        /// Stable item kind.
        item: &'static str,
        /// Provider key, timestamp, symbol, or row identifier when available.
        key: Option<String>,
        /// Description of the repair.
        repair: &'static str,
    },
    /// An aggregate endpoint suppressed a subcall error and returned partial data.
    SuppressedError {
        /// Stable endpoint or mapper name.
        endpoint: &'static str,
        /// Subcall or operation that failed.
        operation: &'static str,
        /// Error text.
        error: String,
    },
}

impl fmt::Display for YfWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DroppedItem {
                endpoint,
                item,
                key,
                reason,
            } => write!(
                f,
                "{endpoint}: dropped {item}{}: {reason}",
                fmt_key(key.as_deref())
            ),
            Self::ProviderFeatureUnavailable {
                endpoint,
                feature,
                reason,
            } => write!(
                f,
                "{endpoint}: provider feature {feature} unavailable: {reason}"
            ),
            Self::RepairedData {
                endpoint,
                item,
                key,
                repair,
            } => write!(
                f,
                "{endpoint}: repaired {item}{}: {repair}",
                fmt_key(key.as_deref())
            ),
            Self::SuppressedError {
                endpoint,
                operation,
                error,
            } => write!(f, "{endpoint}: suppressed {operation} error: {error}"),
        }
    }
}

fn fmt_key(key: Option<&str>) -> String {
    key.map_or_else(String::new, |key| format!(" [{key}]"))
}
