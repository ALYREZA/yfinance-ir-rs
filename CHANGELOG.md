# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-14

### Added

- `Ticker::news` / `NewsBuilder` returning `paft::NewsArticle` from TSETMC Codal prepared filings and supervisor messages (parity with `yfinance-ir` `Ticker.news`).
- Offline httpmock coverage for فولاد news fixtures.

## [0.1.0] - 2026-03-14

### Added

- Initial crate bootstrap with Tokio / Reqwest / `paft` stack and `YfClient` / `Ticker` / `HistoryBuilder` façades.
- TSETMC symbol resolution (Persian normalize, InsCode, exact symbol match) and daily OHLCV history with corporate-action adjustment matching `yfinance-ir`.
- Offline httpmock tests using recorded TSETMC fixtures for فولاد.
- Architecture docs: compatibility matrix, data sources, and module boundaries.
- `justfile` workflow aligned with `yfinance-rs` (`fmt`, `lint`, `test-offline`, live/record helpers) and GitHub Actions CI (MSRV, fmt, lint, offline tests, package dry-run).
