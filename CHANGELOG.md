# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.0] - 2026-12-17

### Added

- yfinance-rs-shaped DX follow-ons:
  - In-memory HTTP response cache (`YfClientBuilder::cache_ttl` /
    `cache_ttl_for` / `cache_max_entries`, `CacheMode`, `CacheEndpoint`)
  - Per-call `CallOptions` on `Ticker` and builders (`cache_mode`,
    `retry_policy`, `data_quality`, `strict`)
  - Lightweight diagnostics (`DataQuality`, `YfResponse`, `YfWarning`) with
    `*_with_diagnostics` on history, download, quotes, search, news, and ticker
  - Batch `quotes()` / `QuotesBuilder`
  - `Ticker::dividends`, `Ticker::splits`, `Ticker::get_history_metadata`
  - `HistoryBuilder::back_adjust` / `DownloadBuilder::back_adjust` (adjusted
    OHL, raw Close)
  - Optional Cargo features `dataframe` and `tracing`

### Compatibility

- Additive and source-compatible with 0.5.x call sites. Existing builders and
  `Ticker` methods keep their previous signatures; new setters and
  `*_with_diagnostics` helpers are optional. A Cargo requirement of `0.6`
  accepts this release; `0.5` does not.

## [0.5.1] - 2026-12-17

### Added

- International `VENUE:SYMBOL` markets: crypto venues (Binance, Coinbase, OKX, Kraken,
  Bybit, Bitget, KuCoin, Gate, MEXC, Bitvavo, Bitstamp, Hyperliquid, CoinGecko,
  DexScreener), crypto-cap charts (`TOTAL`, `TOTAL2`, `TOTAL3`, `BTC.D`, `ETH.D`,
  `USDT.D`), Binance / Bybit / Bitget perpetuals (`.P`) with Binance and Bybit order
  books, Yahoo and Alpaca US listings, MOEX shares, Oanda CFDs, biquote, Polymarket
  and Kalshi probabilities, and CoinMarketCap Fear & Greed / Altcoin Season.
- Optional client keys: `YfClientBuilder::alpaca_credentials`, `oanda_token`,
  `oanda_practice`, and `coinmarketcap_key`. Only Alpaca, Oanda, and the
  CoinMarketCap gauges read them. `world_upstream` redirects those hosts for tests.
- `fear_greed` and `altcoin_season` for the latest gauge reading.

### Compatibility

- Source-compatible with 0.5.0. Existing TSETMC, Codal, SCI, TGJU, and Nobitex/Wallex
  call sites are unchanged. `DataSource`, `InstrumentKind`, and `SearchResult` stay
  `#[non_exhaustive]`. A Cargo requirement of `0.5` accepts this release.

## [0.5.0] - 2026-12-17

### Added

- **TGJU** provider: FX / gold / coin daily history (`USD`, `GOLD18`, `COIN`, …),
  quote/info from the last bar, profile `chartData` fallback when the summary API
  is empty. Prices are Rial and honor `DisplayCurrency`.
- **Crypto** (Nobitex default, Wallex via `YfClientBuilder::crypto_exchange`):
  UDF `1d`/`1h` history, ticker snapshot, and Nobitex order book. Rial-quoted UDF
  bars are Toman on the wire (converted to Rial before display scaling). No `ccxt`
  dependency.
- `CryptoExchange` preference on `YfClient` / `YfClientBuilder`.
- Offline coverage in `tests/tgju_crypto.rs` (including the Python
  `tgju_summary_usd.json` fixture).
- Gated live smoke tests (`tests/live.rs`) mirroring `yfinance-ir` `tests/test_live.py`
  for TSETMC, Codal, SCI, TGJU, and crypto. Excluded from the default offline suite
  via `#[ignore]`; run with `just test-live` (`YF_LIVE=1`) or `just test-record`
  (`YF_RECORD=1`).

### Changed

- TGJU and crypto pairs resolve to live providers instead of `YfError::Unsupported`.
- Compatibility / architecture / data-sources docs now cover all in-scope providers.

## [0.4.0] - 2026-12-16

### Added

- Every current `paft` interval for TSETMC equities, ETFs, bonds, and options. Sub-daily bars (`1s` through `12h`) are rebuilt from the trade feed. `5d`, `1wk`, `1mo`, `3mo`, `6mo`, `1y`, `2y`, `5y`, and `10y` are rolled up from daily bars.
- Sub-day lookbacks (`1m` through `12h`) as an instant window ending at the request clock. Day-and-longer ranges stay calendar windows in Tehran.
- Index history for the same rolled-up candles. Intraday index requests return `YfError::Unsupported`.

### Changed

- Weekly buckets start on Saturday. Month, quarter, half-year, and year buckets use Gregorian boundaries. A `5d` bar is five consecutive trading sessions from the start of the series.
- Corporate-action adjustment is applied per daily session before a roll-up. Split ratios inside a bucket are compounded, dividends are summed, and `close_unadj` stays the raw last close.
- An open-ended intraday range uses the same UTC request clock as its window.

## [0.3.0] - 2026-12-14

### Added

- `HistoryBuilder`: display currency (`IRR` / `IRT`) and calendar overrides, `between_jalali`, Jalali `ytd`, TSETMC index history, SCI monthly CPI, and intraday bars (1m–90m) rebuilt from the trade feed with the Python retry schedule.
- `Ticker::quote` / `info` / `fast_info`, `actions`, `orderbook`, `client_types`, `client_type_history`, `major_holders`, `options`, `option_chain`, `option_chain_on`.
- Codal statements (`income_stmt`, `balance_sheet`, `cashflow`, their quarterly variants, `monthly_activity`) as `StatementTable`.
- SCI CPI series (`CPI`, `CPI_URBAN`, `CPI_RURAL`) from the published workbook.
- `SearchBuilder` and `DownloadBuilder` (concurrent, partial failures reported per symbol).
- Golden outputs generated from the Python reference (`scripts/python_golden.py`) and offline tests comparing against them.

### Changed

- TGJU and crypto symbols resolve to `YfError::Unsupported` with an explicit message.
- `Candle::close_unadj` always carries the raw close (previously the adjusted close when `auto_adjust(false)`).
- Split actions use exact share-count fractions (e.g. `25/18`) instead of millionth rounding.

### Documentation

- Documented news publish-date mapping (`NewsArticle.published_at`): Codal
  `publishDateTime_Gregorian` / `publishDateTime_DEven`, supervisor `dEven`+`hEven`,
  and the current “Tehran wall time tagged as Utc” semantics in README,
  `docs/data-sources.md`, `docs/architecture.md`, and `docs/compatibility.md`.
- Scoped project docs to TSETMC + Codal + SCI (TGJU / crypto deferred).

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
