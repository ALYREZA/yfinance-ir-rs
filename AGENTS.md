# yfinance-ir-rs — Project Specification

## Objective

Develop a production-quality, async-first Rust library for Iranian financial markets.

Port the functionality of `../yfinance-ir` while matching the public API, architectural conventions, developer experience and type system of `../yfinance-rs`.

## Sources of truth

- Python reference: `../yfinance-ir`
- Rust reference: `../yfinance-rs`
- Python reference defines financial behavior, data providers, parsing logic and market conventions.
- Rust reference defines public API design, builders, financial models and engineering conventions.

Record the exact upstream Git commits used as references.

## Architecture

Implement a native Rust library without requiring Python at runtime.

Use Tokio for asynchronous execution, Reqwest for HTTP communication, Serde for serialization and typed errors through thiserror.

Inspect the Rust reference's paft dependency before defining shared financial models. Reuse compatible models and introduce Iranian market extensions only when necessary.

Separate HTTP transport, provider implementations, domain models, public APIs and financial transformations.

Expose a consistent API through YfClient, Ticker, HistoryBuilder, DownloadBuilder, SearchBuilder and feature-specific builders.

## Providers

Implement (in scope):

- TSETMC
- Codal
- Statistical Centre of Iran (SCI)

Deferred (not in current scope; `DataSource` variants may remain for routing/`Unsupported`):

- TGJU
- Nobitex
- Wallex

Provider selection must be performed automatically through symbol resolution.

Do not invent API endpoints. Extract endpoint paths, request parameters, headers, response schemas and parsing rules from the Python implementation.

## Financial correctness

Preserve Python reference behavior for adjusted historical prices, corporate actions, intraday aggregation, trading dates and symbol normalization.

Distinguish IRR and IRT (Toman). Use decimal arithmetic for monetary values.

Support Persian and Arabic character normalization, Jalali date inputs and Tehran timezone semantics.

Client-wide defaults for display currency and calendar, with per-builder overrides. Candle timestamps remain Gregorian `DateTime<Utc>`.

Represent missing financial information explicitly.

Never fabricate missing data.

Return typed errors for unsupported provider capabilities.

## Public API compatibility

Preserve yfinance-rs naming conventions and method signatures wherever semantically appropriate.

Support:

- Ticker::new
- YfClient::default
- YfClient::builder
- Ticker::history
- Ticker::quote
- Ticker::info
- Ticker::fast_info
- Ticker::actions
- DownloadBuilder
- HistoryBuilder
- SearchBuilder

Add Iranian market-specific methods (orderbook, Codal statements, SCI CPI, Jalali helpers, currency prefs) without changing the conventions of the shared API.

## Testing

Reuse the Python reference's recorded HTTP fixtures where licensing permits.

Build deterministic offline tests for every provider.

Generate golden outputs from the Python implementation and compare Rust outputs against them.

Test currency conversion, date conversion, symbol normalization, corporate actions, retries, missing values, partial batch failures and intraday aggregation.

Separate live network tests from default offline tests.

## Implementation process

Before writing implementation code:

1. Inspect both upstream repositories.
2. Create docs/compatibility.md containing a complete feature-parity matrix.
3. Create docs/data-sources.md containing the actual provider endpoints and response schemas.
4. Create docs/architecture.md describing the module boundaries and public API.
5. Establish the initial Cargo manifest.
6. Implement the core infrastructure and first TSETMC history vertical slice.

Implement subsequent features incrementally.

Do not generate placeholder implementations and present them as completed functionality.

## Quality gates

Prefer the `just` workflow (same shape as `yfinance-rs`):

- `just fmt` / `just fmt-check`
- `just lint` (pedantic + nursery Clippy, `-D warnings`)
- `just test-offline`
- `just test-minimal` (`cargo test --no-default-features`)
- `just doc`
- or `just check` for the combined offline pre-PR gate

Equivalent cargo commands:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features -- -W clippy::all -W clippy::cargo -W clippy::pedantic -W clippy::nursery -A clippy::multiple-crate-versions -D warnings`
- `cargo test --all-features` / `cargo test --features test-mode`
- `cargo test --no-default-features`
- `cargo doc --all-features --no-deps`

All public APIs must have Rustdoc documentation and appropriate examples.

Preserve applicable upstream MIT copyright notices.

Use semantic versioning for the Rust crate. Begin with version 0.1.0.
