# Feature parity matrix

Upstream references (pinned for this crate revision):

| Reference | Path | Commit | Version |
|-----------|------|--------|---------|
| Python behavior | `../yfinance-ir` | `6e9f039acb9fd017259f2d52357e0336fb6fa1d7` | `2026.11.3` |
| Rust API / engineering | `../yfinance-rs` | `bad87d52e0bf7338c9fb7a005c2fbaf1e0259fe1` | `0.9.1` |

Status legend: **Done** · **Partial** · **Planned** · **N/A** (Yahoo-only concept with no Iranian equivalent)

## Public façade (yfinance-rs shape)

| Capability | yfinance-rs | yfinance-ir (Python) | yfinance-ir-rs | Notes |
|------------|-------------|----------------------|----------------|-------|
| `YfClient::default` / `builder` | Yes | No dedicated client (shared `requests.Session`) | Done | Async `reqwest` client with TSETMC headers / retry |
| `Ticker::new` | Yes | `Ticker(symbol)` | Done | Takes `&YfClient` |
| `Ticker::history` | Yes | `Ticker.history(**kwargs)` | Done | Daily TSETMC equity path first |
| `HistoryBuilder` | Yes | Internal `history.history()` | Done | `range` / `between` / `interval` / `auto_adjust` / `actions` |
| `Ticker::quote` | Yes | via `info` / closing price | Planned | TSETMC `GetClosingPriceInfo` |
| `Ticker::info` / `fast_info` | Yes | `Ticker.info` | Planned | Equity / ETF / index / TGJU / SCI / crypto shapes |
| `Ticker::actions` | Yes | `dividends` / `splits` / `actions` | Partial | Computed inside history; dedicated API next |
| `DownloadBuilder` | Yes | `download()` / `Tickers` | Planned | Concurrent multi-symbol |
| `SearchBuilder` | Yes | `Search` | Planned | TSETMC instrument search |
| Quotes batch builder | Yes | N/A | Planned | Optional convenience |
| Fundamentals builders | Yes (Yahoo) | Codal statements | Planned | Codal letter → sheet parse |
| Options | Yes | `option_chain` | Planned | TSETMC option market watch |
| News | Yes | Codal prepared + supervisor msgs | Done | `Ticker::news` / `NewsBuilder` → `paft::NewsArticle` |
| Holders | Yes | `major_holders` | Planned | TSETMC shareholders |
| ESG / analysis / screener / stream | Yes | N/A | N/A | No Iranian provider analogue |

## Providers

| Provider | History | Quote / info | Search / resolve | Order book | Fundamentals | Status |
|----------|---------|--------------|------------------|------------|--------------|--------|
| TSETMC | Daily OHLCV + adjust/share-change; intraday from trades | Closing info, identity, ETF NAV | Symbol, InsCode, index name | Best limits | Via Codal prepared links | History Done; rest Planned |
| Codal | N/A | N/A | Letter search | N/A | Income / balance / cashflow / monthly | Planned |
| TGJU | Daily FX / gold / coin (IRR) | Last bar → info | Alias / slug resolve | N/A | N/A | Planned |
| SCI (amar.org.ir) | Monthly CPI | Inflation fields | `CPI` / `CPI_URBAN` / `CPI_RURAL` | N/A | N/A | Planned |
| Nobitex | UDF OHLCV | Ticker + order book | `BASE-IRT` / `BASE-USDT` | REST + Rial→Toman | N/A | Planned |
| Wallex | UDF OHLCV | Ticker | Same pair grammar | via exchange API | N/A | Planned |

## Financial behavior

| Behavior | Python | Rust target | Status |
|----------|--------|-------------|--------|
| TSETMC reverse cumulative adjust factors | Yes | Same ratios / landing rules | Done (daily) |
| Dividend vs split (±3 day share-change match) | Yes | Same | Done (daily) |
| ETF skips share-change bonus inference | Yes | Same | Done |
| Drop zero-volume & zero-count calendar rows | Yes | Same | Done |
| `end` exclusive; period tokens incl. Jalali `ytd` | Yes | Same | Partial (range + between; period aliases next) |
| Intraday trade rebuild + backend retry | Yes | Same | Planned |
| Persian / Arabic normalize + ZWNJ | Yes | Same | Done |
| IRR vs IRT (Toman) vs USDT | Documented | `paft::Currency` (`IRR`, Other `IRT`, `USDT`) | Partial |
| Jalali inputs / `JDate` column | Yes | Planned helper + optional field | Planned |
| Asia/Tehran intraday timestamps | Yes | Planned | Planned |
| Missing data never fabricated | Yes | Explicit `Option` / typed errors | Done |
| Unsupported capability → typed error | N/A (Python raises) | `YfError::Unsupported` | Done |

## Testing

| Area | Python | Rust | Status |
|------|--------|------|--------|
| Offline HTTP fixtures | `tests/fixtures/` + `responses` | Reuse fixtures + `httpmock` | Partial (TSETMC history) |
| Live network gated | `@pytest.mark.live` | `YF_LIVE=1` / ignored | Planned |
| Golden parity vs Python | Implicit via fixtures | Explicit golden comparison | Planned |
| Quality gates (`fmt` / `clippy -D` / `test` / `doc`) | ruff / pytest | Same as AGENTS.md | Done for current slice |
