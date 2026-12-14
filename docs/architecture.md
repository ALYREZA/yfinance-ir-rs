# Architecture

`yfinance-ir-rs` is a native async Rust library for Iranian market data. It ports
financial behavior from `yfinance-ir` while matching the public API shape and
engineering conventions of `yfinance-rs`.

Pinned Rust reference: `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1` (`yfinance-rs` 0.9.1).

## Goals

- No Python at runtime.
- Tokio + Reqwest + Serde; decimal money via `paft` / `rust_decimal`.
- Typed errors; never fabricate missing values.
- Automatic provider selection through symbol resolution (TSETMC / SCI; Codal via equity tickers).
- Client-wide display currency and calendar prefs with per-builder overrides.
- Offline-first tests using recorded fixtures from the Python package.

## Module boundaries

```
Public API          Ticker, HistoryBuilder, DownloadBuilder, SearchBuilder, …
        │
Resolve             normalize + Instrument + provider routing
        │
History / feature   adjust, assemble, period windowing, fundamentals
        │
Providers           tsetmc | sci | codal   (wire + HTTP paths)
        │
Core                YfClient, prefs, net, retry, errors, conversions
        │
paft                Candle, Ohlc, Action, Currency, Money, Interval, Range, …
```

| Layer | Crate path | Responsibility |
|-------|------------|----------------|
| Public façade | `ticker`, `history`, `download`, `search`, `quote`, `fundamentals`, `lib` | yfinance-rs-like builders and methods |
| Resolve | `resolve` | Persian normalize, Instrument, CPI aliases, TSETMC routing |
| Providers | `providers::{tsetmc,codal,sci}` | Exact upstream URLs, headers, Serde wire types |
| History transforms | `history` | Daily/index/intraday/SCI fetch, corporate-action factors |
| Core | `core` | Client builder, prefs, HTTP GET, retry, `YfError`, currency/date helpers |
| Domain models | `paft` (+ thin IR extensions only when needed) | Public financial types |

Provider modules must not leak into the public API except through documented
builders. Wire structs stay `pub(crate)`.

## Date and currency prefs

- `DisplayCurrency::{Irr, Irt}` — default Rial; IRT = Rial ÷ 10. SCI index levels ignore currency.
- `CalendarPref::{Gregorian, Jalali}` — affects period/`ytd` (1 Farvardin), Jalali string parsing, optional Jalali labels. **`Candle.ts` stays Gregorian `DateTime<Utc>`.**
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
config, display prefs, and configurable base URLs (TSETMC, Codal, SCI) for tests.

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

## Deferred providers

TGJU and crypto (`DataSource::Tgju` / `Crypto`) resolve to `YfError::Unsupported`
until implemented. Symbol grammar for crypto pairs is still recognized so callers
get a clear unsupported error rather than a silent TSETMC miss.

## Testing layout

```
tests/
  fixtures/          # copied / licensed from yfinance-ir fixtures
  common/            # httpmock helpers, fixture loaders
  history_tsetmc.rs
  …
```

Live tests stay behind `YF_LIVE=1` and are ignored by default.

## Licensing

Preserve MIT notices from both upstreams where code or fixtures are derived:

- Copyright (c) 2026 Kiyarash Fazeli (`yfinance-ir`)
- Copyright (c) 2025 Giovanni Ramistella (`yfinance-rs`)
