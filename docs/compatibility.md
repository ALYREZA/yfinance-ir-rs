# Feature parity matrix

Crate version: **0.6.0** (see [`CHANGELOG.md`](../CHANGELOG.md)).

Upstream references (pinned for this crate revision):

| Reference | Path | Commit | Version |
|-----------|------|--------|---------|
| Python behavior | `../yfinance-ir` | `6e9f039acb9fd017259f2d52357e0336fb6fa1d7` | `2026.11.3` |
| Rust API / engineering | `../yfinance-rs` | `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1` | `0.9.1` |

**In-scope providers:** TSETMC, Codal, SCI, TGJU, Nobitex / Wallex, and `VENUE:SYMBOL` world venues (crypto exchanges, crypto-cap, Yahoo, Alpaca, MOEX, Oanda, biquote, Polymarket, Kalshi, CoinMarketCap gauges).

Status legend: **Done** · **Partial** · **Planned** · **Deferred** · **N/A**

## Public façade (yfinance-rs shape)

| Capability | yfinance-rs | yfinance-ir (Python) | yfinance-ir-rs | Notes |
|------------|-------------|----------------------|----------------|-------|
| `YfClient::default` / `builder` | Yes | No dedicated client | Done | + display currency, calendar, crypto exchange; optional `cache_ttl` / `cache_ttl_for`; Alpaca / Oanda / CoinMarketCap keys when those sources are used |
| `CallOptions` / `CacheMode` | Yes | N/A | Done | On `Ticker` + builders; task-local HTTP retry/cache |
| `DataQuality` / `YfResponse` | Yes | N/A | Done | Lightweight diagnostics; dual `*_with_diagnostics` |
| `Ticker::new` | Yes | `Ticker(symbol)` | Done | Takes `&YfClient` |
| `Ticker::history` | Yes | `Ticker.history(**kwargs)` | Done | TSETMC, SCI, TGJU, local crypto, and world venues at their native intervals |
| `HistoryBuilder` | Yes | Internal `history.history()` | Done | `range` / `between` / `between_jalali` / `currency` / `calendar` / `back_adjust` |
| `Ticker::quote` | Yes | via `info` / closing price | Done | TSETMC, TGJU, crypto, SCI, world venues (crypto-cap charts are history-only) |
| `quotes` / `QuotesBuilder` | Yes | N/A | Done | Concurrent per-symbol quotes |
| `Ticker::info` / `fast_info` | Yes | `Ticker.info` | Done | Equity / ETF / index / SCI / TGJU / crypto shapes |
| `Ticker::actions` | Yes | `dividends` / `splits` / `actions` | Done | + thin `dividends()` / `splits()` / `get_history_metadata()` |
| `DownloadBuilder` | Yes | `download()` / `Tickers` | Done | Concurrent multi-symbol; `back_adjust`; diagnostics |
| `SearchBuilder` | Yes | `Search` | Done | TSETMC; `VENUE:` search where the venue publishes a list or search endpoint |
| Cargo `dataframe` / `tracing` | Yes | N/A | Done | Optional features |
| Fundamentals builders | Yes (Yahoo) | Codal statements | Done | Income / BS / CF / monthly |
| Options | Yes | `option_chain` | Done | `options()` → Unix timestamps; `option_chain(Option<i64>)`; `option_chain_on(&str)` accepts Jalali |
| News | Yes | Codal prepared + supervisor msgs | Done | `Ticker::news` / `NewsBuilder` → `NewsArticle.published_at` (see [data-sources news dates](data-sources.md#news-dates)) |
| Holders | Yes | `major_holders` | Done | TSETMC shareholders |
| Order book / client types | N/A | `orderbook` / `client_types` | Done | TSETMC extras; Nobitex; Binance and Bybit (spot and perpetual) |
| ESG / analysis / screener / stream | Yes | N/A | N/A | No Iranian provider analogue |

## Providers

| Provider | History | Quote / info | Search / resolve | Order book | Fundamentals | Status |
|----------|---------|--------------|------------------|------------|--------------|--------|
| TSETMC | Daily OHLCV + adjust; index; intraday from trades | Closing info, identity, ETF NAV | Symbol, InsCode, index name | Best limits | Via Codal | Done |
| Codal | N/A | N/A | Letter search | N/A | Income / balance / cashflow / monthly | Done |
| SCI (amar.org.ir) | Monthly CPI | Inflation fields | `CPI` / `CPI_URBAN` / `CPI_RURAL` | N/A | N/A | Done |
| TGJU | Daily OHLC (summary-table + profile chart fallback) | Last bar / info | Alias + slug | N/A | N/A | Done |
| Nobitex / Wallex | UDF `1d` / `1h` (Toman for Rial quotes) | `/market/stats` / markets | Pair grammar offline | Nobitex `/v3/orderbook` | N/A | Done |
| World `VENUE:SYMBOL` | Native candles (no silent roll-up) | Venue ticker or last candles | Prefix offline; text search on Binance, Bybit, OKX, Yahoo, CoinGecko, DexScreener, MOEX, Polymarket | Binance and Bybit | N/A | Done. Keys only for Alpaca, Oanda, and CoinMarketCap gauges ([credentials](data-sources.md#credentials)) |

## Financial behavior

| Behavior | Python | Rust target | Status |
|----------|--------|-------------|--------|
| TSETMC reverse cumulative adjust factors | Yes | Same ratios / landing rules | Done |
| Dividend vs split (±3 day share-change match) | Yes | Same | Done |
| ETF skips share-change bonus inference | Yes | Same | Done |
| Drop zero-volume & zero-count calendar rows | Yes | Same | Done |
| `end` exclusive; period tokens incl. Jalali `ytd` | Yes | Same | Done |
| Intraday trade rebuild + backend retry | Yes | Same | Done |
| Persian / Arabic normalize + ZWNJ | Yes | Same | Done |
| IRR vs IRT (Toman) display switching | Documented | Client + builder prefs | Done |
| Jalali inputs / calendar pref | Yes | Helpers + client/builder prefs | Done |
| News publish timestamps | Raw strings / `dEven` | `NewsArticle.published_at` (`DateTime<Utc>`) | Done | Codal Gregorian preferred; supervisor `dEven`+`hEven`; wall time tagged Utc (no IRST offset yet) |
| Asia/Tehran intraday timestamps | Yes | `HistoryMeta` | Done |
| Missing data never fabricated | Yes | Explicit `Option` / typed errors | Done |
| Unsupported capability → typed error | N/A (Python raises) | `YfError::Unsupported` | Done |

## Testing

| Area | Python | Rust | Status |
|------|--------|------|--------|
| Offline HTTP fixtures | `tests/fixtures/` + `responses` | Reuse fixtures + `httpmock` | Done |
| Live network gated | `@pytest.mark.live` | `YF_LIVE=1` / `YF_RECORD=1` + `#[ignore]` (`tests/live.rs`; `just test-live`) | Done |
| Golden parity vs Python | Implicit via fixtures | `scripts/python_golden.py` → `tests/fixtures/golden/`; compared by `golden_*`, `intraday_tsetmc`, `sci_cpi` tests | Done |
| Quality gates (`fmt` / `clippy -D` / `test` / `doc`) | ruff / pytest | Same as AGENTS.md | Done |
