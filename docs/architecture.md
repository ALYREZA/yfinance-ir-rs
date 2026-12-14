# Architecture

`yfinance-ir-rs` is a native async Rust library for Iranian market data. It ports
financial behavior from `yfinance-ir` while matching the public API shape and
engineering conventions of `yfinance-rs`.

Pinned Rust reference: `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1` (`yfinance-rs` 0.9.1).

## Goals

- No Python at runtime.
- Tokio + Reqwest + Serde; decimal money via `paft` / `rust_decimal`.
- Typed errors; never fabricate missing values.
- Automatic provider selection through symbol resolution.
- Offline-first tests using recorded fixtures from the Python package.

## Module boundaries

```
Public API          Ticker, HistoryBuilder, (later Download/Search/…)
        │
Resolve             normalize + Instrument + provider routing
        │
History / feature   adjust, assemble, period windowing
        │
Providers           tsetmc | tgju | sci | codal | crypto   (wire + HTTP paths)
        │
Core                YfClient, net, retry, errors, conversions
        │
paft                Candle, Ohlc, Action, Currency, Money, Interval, Range, …
```

| Layer | Crate path | Responsibility |
|-------|------------|----------------|
| Public façade | `ticker`, `history`, `lib` re-exports | yfinance-rs-like builders and methods |
| Resolve | `resolve` | Persian normalize, Instrument, cache, provider kind |
| Providers | `providers::*` | Exact upstream URLs, headers, Serde wire types, unwrap envelopes |
| History transforms | `history` | Daily fetch, corporate-action factors, candle assembly |
| Core | `core` | Client builder, HTTP GET, retry/backoff, `YfError`, f64→Decimal helpers |
| Domain models | `paft` (+ thin IR extensions only when needed) | Public financial types |

Provider modules must not leak into the public API except through documented
builders. Wire structs stay `pub(crate)`.

## Public API (initial vertical slice)

```rust
let client = YfClient::default();
let ticker = Ticker::new(&client, "فولاد");
let candles = ticker.history(Some(Range::M6), Some(Interval::D1), false).await?;

let candles = HistoryBuilder::new(&client, "فولاد")
    .auto_adjust(true)
    .actions(true)
    .fetch()
    .await?;
```

Construction conventions match `yfinance-rs`:

1. `YfClient::default()` or `YfClient::builder()…build()?`
2. `Ticker::new(&client, symbol)` or `HistoryBuilder::new(&client, symbol)`
3. Fluent setters returning `Self`
4. Terminal `async` `fetch` / `history`

Iranian-specific knobs (Jalali column, crypto exchange preference, etc.) are
added as extra builder methods without renaming shared methods.

## Client

`YfClient` owns a shared `reqwest::Client` (via `Arc`), default timeouts, retry
config, optional response cache, and configurable base URLs (so tests can point
at `httpmock`).

TSETMC requests always attach Origin/Referer. Other hosts use the shared UA only.

## Errors

Hand-rolled `YfError` (same spirit as `yfinance-rs`; `thiserror` may be used
internally but the public enum mirrors the reference style):

- Transport: `Http`, `Status`, `RateLimited`, `ServerError`, `Blocked`
- Data: `NotFound`, `MissingData`, `InvalidData`, `Json`, `Url`
- Caller: `InvalidParams`, `Unsupported` (provider/capability)
- Money: `Money` (from `paft`)

## Currencies

| Source | Unit |
|--------|------|
| TSETMC / TGJU / options | IRR (Rial) — ISO via `paft` |
| Crypto `*-IRT` | IRT (Toman) — `Currency::other("IRT")` when needed |
| Crypto `*-USDT` | USDT |
| SCI | dimensionless index (not money) |

## Testing layout

```
tests/
  fixtures/          # copied / licensed from yfinance-ir fixtures
  common.rs          # httpmock helpers, fixture loaders
  history_tsetmc.rs  # offline daily + adjust parity
```

Feature `test-mode` may later enable fixture recording (`YF_RECORD=1`). Live
tests stay behind `YF_LIVE=1` and are ignored by default.

## Incremental roadmap

1. **Done in first slice:** core client + resolve (TSETMC) + daily adjusted history.
2. Quote / info / search / download.
3. Intraday trade rebuild.
4. TGJU, SCI, Codal, crypto providers.
5. Options, holders, fundamentals façades (news Done in 0.2.0).
6. Golden file parity harness against Python outputs.

## Licensing

Preserve MIT notices from both upstreams where code or fixtures are derived:

- Copyright (c) 2026 Kiyarash Fazeli (`yfinance-ir`)
- Copyright (c) 2025 Giovanni Ramistella (`yfinance-rs`)
