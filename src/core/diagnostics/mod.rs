//! Lightweight data-quality diagnostics (yfinance-rs-shaped façade).

#![allow(clippy::redundant_pub_crate)]

mod issue;
mod response;
mod warning;

pub use issue::ProjectionIssue;
pub use response::{DataQuality, YfDiagnostics, YfResponse};
pub use warning::YfWarning;

pub(crate) use response::DiagnosticsRecorder;
