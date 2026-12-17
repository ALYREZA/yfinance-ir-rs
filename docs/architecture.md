# Architecture

`yfinance-ir-rs` is a native async Rust library for Iranian market data. It ports
financial behavior from `yfinance-ir` while matching the public API shape and
engineering conventions of `yfinance-rs`.

Pinned Rust reference: `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1` (`yfinance-rs` 0.9.1).

## Goals

- No Python at runtime.
- Tokio + Reqwest + Serde; decimal money via `paft` / `rust_decimal`.
- Typed errors; never fabricate missing values.
- Automatic provider selection through symbol resolution (TSETMC / SCI / TGJU /
  crypto / `VENUE:SYMBOL` world venues; Codal via equity tickers).
- Client-wide display currency, calendar, and crypto-exchange prefs with
  per-builder overrides where applicable.
- Offline-first tests using recorded fixtures from the Python package.

## Module boundaries

```
Public API          Ticker, HistoryBuilder, DownloadBuilder, SearchBuilder, …
        │
Resolve             normalize + Instrument + provider routing
        │
History / feature   adjust, assemble, period windowing, fundamentals
        │
Providers           tsetmc | sci | codal | tgju | crypto | world   (wire + HTTP paths)
        │
Core                YfClient, prefs, net, retry, errors, conversions
        │
paft                Candle, Ohlc, Action, Currency, Money, Interval, Range, …
```

| Layer | Crate path | Responsibility |
|-------|------------|----------------|
| Public façade | `ticker`, `history`, `download`, `search`, `quote`, `fundamentals`, `market`, `lib` | yfinance-rs-like builders and methods |
| Resolve | `resolve` | Persian normalize, Instrument, CPI / TGJU / crypto / TSETMC routing |
| Providers | `providers::{tsetmc,codal,sci,tgju,crypto,world}` | Exact upstream URLs, headers, Serde wire types |
| History transforms | `history` | Daily/index/intraday/SCI/TGJU/crypto fetch, corporate-action factors |
| Core | `core` | Client builder, prefs (`DisplayCurrency`, `CalendarPref`, `CryptoExchange`), HTTP GET, retry, `YfError` |
| Domain models | `paft` (+ thin IR extensions only when needed) | Public financial types |

Provider modules must not leak into the public API except through documented
builders. Wire structs stay `pub(crate)`.

## Date and currency prefs

- `DisplayCurrency::{Irr, Irt}` — default Rial; IRT = Rial ÷ 10. SCI index levels ignore currency. TGJU is Rial; crypto UDF Rial quotes are Toman and converted to Rial before this scale. World-venue prices are not scaled.
- Credentials are optional builder fields, not environment variables. Only Alpaca (`alpaca_credentials`), Oanda (`oanda_token`), and CoinMarketCap gauges (`coinmarketcap_key`) require one. See [Credentials](data-sources.md#credentials). `world_upstream` redirects those hosts for offline tests.
- `CalendarPref::{Gregorian, Jalali}` — affects period/`ytd` (1 Farvardin), Jalali string parsing, optional Jalali labels. **`Candle.ts` stays Gregorian `DateTime<Utc>`.**
- `CryptoExchange::{Nobitex, Wallex}` — default Nobitex; set on `YfClientBuilder::crypto_exchange`.
- Set on `YfClientBuilder`; override on builders via `.currency(...)` / `.calendar(...)`.
- **News** ignores calendar/currency prefs. See [News dates](data-sources.md#news-dates):
  Codal uses `publishDateTime_Gregorian` (fallback `publishDateTime_DEven`);
  supervisor messages use `dEven` + `hEven`. Both land on `NewsArticle.published_at`
  as civil wall time tagged `Utc` (Tehran offset not applied yet).

## Public API

```rust
let client = YfClient::builder()
    .display_currency(DisplayCurrency::Irt)
    .calendar(CalendarPref::Jalali)
    .build()?;

let ticker = Ticker::new(&client, "فولاد");
let candles = ticker.history(Some(Range::M6), Some(Interval::D1), false).await?;

let candles = HistoryBuilder::new(&client, "فولاد")
    .currency(Currency::other("IRT"))
    .between_jalali(1403, 1, 1, 1403, 7, 1)
    .auto_adjust(true)
    .fetch()
    .await?;
```

Construction conventions match `yfinance-rs`:

1. `YfClient::default()` or `YfClient::builder()…build()?`
2. `Ticker::new(&client, symbol)` or feature builders
3. Fluent setters returning `Self`
4. Terminal `async` `fetch` / `history`

## Client

`YfClient` owns a shared `reqwest::Client` (via `Arc`), default timeouts, retry
config, display prefs, optional in-memory HTTP response cache (`moka`, enabled
via `cache_ttl` / `cache_ttl_for`), and configurable base URLs (TSETMC, Codal,
SCI, …) for tests.

Per-call overrides live on [`CallOptions`](../src/core/call_options.rs)
(`cache_mode`, `retry_policy`, `data_quality` / `strict`). Builders and
`Ticker` carry options; the HTTP layer reads them from a Tokio task-local set
for the duration of each public fetch.

Lightweight diagnostics (`DataQuality`, `YfResponse`, `YfWarning`) wrap
partial-failure paths (download, batch quotes) without a full Yahoo-style wire
projection rewrite.

TSETMC requests always attach Origin/Referer. Other hosts use the shared UA only.

## Errors

Hand-rolled `YfError` (same spirit as `yfinance-rs`):

- Transport: `Http`, `Status`, `RateLimited`, `ServerError`, `Blocked`
- Data: `NotFound`, `MissingData`, `InvalidData`, `Json`, `Url`
- Caller: `InvalidParams`, `Unsupported` (provider/capability)
- Money: `Money` (from `paft`)

## Currencies

| Source | Unit |
|--------|------|
| TSETMC / options / Codal amounts | IRR (Rial) by default; switchable to IRT |
| SCI | dimensionless index (not money) |

## TGJU and crypto

- **TGJU** (`DataSource::Tgju`): FX / gold / coin aliases (`USD`, `GOLD18`, …) and
  bare slugs resolve offline; daily history from `summary-table-data` with a
  profile `chartData` fallback. Prices are Rial and follow `DisplayCurrency`.
- **Crypto** (`DataSource::Crypto`): `BTC-IRT`-style pairs resolve offline.
  History uses the exchange UDF feed (Nobitex default, Wallex optional via
  [`CryptoExchange`](../src/core/prefs.rs)); Rial-quoted UDF bars are Toman and
  are converted to Rial before display scaling. Order books use Nobitex
  `/v3/orderbook` (Rial wire).

## Testing layout

```
tests/
  fixtures/          # copied / licensed from yfinance-ir fixtures
  common/            # httpmock helpers, fixture loaders, live gates
  history_tsetmc.rs
  live.rs            # #[ignore] smoke tests; YF_LIVE=1 / YF_RECORD=1
  …
```

Live tests are `#[ignore]` and early-return unless `YF_LIVE=1` or `YF_RECORD=1`
(`just test-live` / `just test-record`).

## Licensing

Preserve MIT notices from both upstreams where code or fixtures are derived:

- Copyright (c) 2026 Kiyarash Fazeli (`yfinance-ir`)
- Copyright (c) 2025 Giovanni Ramistella (`yfinance-rs`)
