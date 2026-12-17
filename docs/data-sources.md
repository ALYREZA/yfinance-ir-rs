# Data sources

Endpoints, headers, and response shapes are extracted from `../yfinance-ir`
(`yfinance_ir/sources/`). Do not invent paths. Wire types in this crate mirror
these envelopes; public models use `paft`.

Pinned Python commit: `6e9f039acb9fd017259f2d52357e0336fb6fa1d7`.

## Shared HTTP

- Browser `User-Agent` (Chrome on Windows), `Accept: application/json, text/plain, */*`,
  `Accept-Language: fa,en;q=0.8`.
- Per-host throttle (`min_interval`, default 0.1 s in Python).
- Retry on 429 / 502 / 503 / 504.
- WAF / block body markers → `Blocked` error; bare 429 → `RateLimited`.

## TSETMC

| | |
|---|---|
| **Base** | `https://cdn.tsetmc.com/api` |
| **Legacy** | `https://old.tsetmc.com` |
| **Extra headers** | `Referer: https://www.tsetmc.com/`, `Origin: https://www.tsetmc.com` |
| **Envelope** | JSON `{"camelCaseKey": payload}` — unwrap the single top-level key |

| Function | Path | Envelope key | Notes |
|----------|------|--------------|-------|
| search | `/Instrument/GetInstrumentSearch/{query}` | `instrumentSearch` | `cIsin` always null; Persian text only |
| identity | `/Instrument/GetInstrumentIdentity/{ins}` | `instrumentIdentity` | Supplies ISIN, name, market title |
| info | `/Instrument/GetInstrumentInfo/{ins}` | `instrumentInfo` | |
| daily list | `/ClosingPrice/GetClosingPriceDailyList/{ins}/{top}` | `closingPriceDaily` | `top=0` = full history |
| closing info | `/ClosingPrice/GetClosingPriceInfo/{ins}` | `closingPriceInfo` | Live quote / last `dEven` |
| best limits | `/BestLimits/{ins}` | `bestLimits` | Order book |
| client type | `/ClientType/GetClientType/{ins}/1/0` | `clientType` | Volumes/counts only |
| client type history | `{OLD}/tsev2/data/clienttype.aspx?i={ins}` | text | 13 CSV fields per semicolon row |
| price adjust | `/ClosingPrice/GetPriceAdjustList/{ins}` | `priceAdjust` | `dEven`, `pClosing`, `pClosingNotAdjusted` |
| share change | `/Instrument/GetInstrumentShareChange/{ins}` | `instrumentShareChange` | `numberOfShareOld/New` |
| shareholders | `/Shareholder/{ins}/{deven}` | `shareShareholder` | |
| codal prepared | `/Codal/GetPreparedDataByInsCode/{top}/{ins}` | `preparedData` | See [News dates](#news-dates) |
| messages | `/Msg/GetMsgByInsCode/{ins}` | `msg` (single-key unwrap) | Fields used: `tseMsgIdn`, `dEven`, `hEven`, `tseTitle`, `tseDesc` |
| indices | `/Index/GetIndexB1LastAll/All/{flow}` | `indexB1` | flow 1 بورس, 2 فرابورس |
| index history | `/Index/GetIndexB2History/{ins}` | `indexB2` | Close/high/low only |
| ETF | `/Fund/GetETFByInsCode/{ins}` | `etf` | HTTP 500 for non-funds |
| market overview | `/MarketData/GetMarketOverview/{flow}` | — | |
| trade history | `/Trade/GetTradeHistory/{ins}/{deven}/false` | `tradeHistory` | Past session; flaky backends |
| trades (latest) | `/Trade/GetTrade/{ins}` | `trade` | Same row shape |
| option watch | `/Instrument/GetInstrumentOptionMarketWatch/{flow}` | `instrumentOptMarketWatch` | flow 0 = both |

### Daily bar fields (equity)

| Wire | Meaning |
|------|---------|
| `dEven` | Session date `YYYYMMDD` |
| `priceFirst` / `priceMax` / `priceMin` | Open / high / low |
| `pClosing` | Close |
| `pDrCotVal` | Last |
| `qTotTran5J` | Volume |
| `qTotCap` | Value |
| `zTotTran` | Trade count |

Drop rows where `Volume == 0` and `Count == 0`.

### Adjustment

- Factor per event: `min(pClosing*) / max(pClosing*)` (= adjusted / unadjusted).
- Bars **strictly before** ex-date × product of later factors.
- Cash `unadjusted - adjusted` → dividend unless a share-change is within ±3 days → split `new/old`.
- Unmatched share changes → bonus: split `new/old`, price factor `old/new` (skipped for ETFs).
- Actions land on first bar ≥ ex-date.

TEDPIX InsCode constant: `32097828799138957`.

### News dates

`Ticker::news` / `NewsBuilder` map both sources into `paft::NewsArticle.published_at`
(`DateTime<Utc>`). `CalendarPref` does **not** change news timestamps.

| Source | Upstream fields | How Rust builds `published_at` |
|--------|-----------------|--------------------------------|
| Codal prepared | Prefer `publishDateTime_Gregorian` (e.g. `2026-08-26T15:23:52`); else `publishDateTime_DEven` | Parse Gregorian as naive wall clock → store as `Utc` with the same Y-M-D H:M:S (no Tehran offset applied). Fallback: `dEven` at `00:00:00`. |
| Supervisor msg | `dEven` (`YYYYMMDD`) + `hEven` (`HHMMSS`, default `0`) | Combine into naive local wall time → store as `Utc` the same way. |

Python `yfinance-ir` keeps raw strings (`publishDate` / `publishDEven`) and does not
expose supervisor `hEven` on the news dict. Rust always normalizes to one
`published_at` instant for `paft` compatibility.

**Timezone note:** TSETMC Codal Gregorian strings and `hEven` are Tehran session
wall times without an offset. This crate currently tags them as `Utc` without
converting `Asia/Tehran → UTC`. Callers that need true UTC should interpret the
civil time in Tehran (UTC+3:30) themselves until an offset-aware mapping lands.

Rows without a usable date are dropped. Codal `uuid` prefers `tracingNo`, then
`id`. Supervisor `uuid` is `tseMsgIdn` when present.

## Codal

| | |
|---|---|
| **Search** | `https://search.codal.ir/api/search/v2/q` |
| **Pages** | `https://www.codal.ir` + letter `Url` |

Query params (exact names): `Symbol`, `Category`, `PublisherType`, `LetterType`,
`Length`, `Audited`, `NotAudited`, `Mains`, `Childs`, `Consolidatable`,
`NotConsolidatable`, `AuditorRef`, `CompanyState`, `CompanyType`, `PageNumber`,
`TracingNo`, `Publisher`, `IsNotAudited`, `FromDate`, `ToDate` (Jalali `YYYY/MM/DD`).

Response: `{ Total, Page, Letters, IsAttacker }` — `Page` is page **count**.

Sheet IDs: balance `0`, income `1`, cashflow `9`. Datasource scraped from
`var datasource = {...};` in letter HTML.

## TGJU

| | |
|---|---|
| **API** | `https://api.tgju.org/v1/market` |
| **History** | `GET /indicator/summary-table-data/{slug}?lang=fa&order_dir=asc&draw=1&start=0&length=100000` |
| **Profile fallback** | `GET https://www.tgju.org/profile/{slug}` → scrape `chartData: [[ms, price], …]` |

Response `data` rows: `[open, low, high, close, chg_html, pct_html, "YYYY/MM/DD", jalali]`.
Prices are Rial. Aliases: `USD→price_dollar_rl`, `EUR`, `GOLD18`, `COIN`, …

## Statistical Centre of Iran (SCI)

| | |
|---|---|
| **Site** | `https://amar.org.ir` |
| **Prices page** | `https://amar.org.ir/prices` |
| **TLS** | Intermediate missing → Python uses `verify=False` for these GETs |

Scrape newest `/Portals/0/Statistics/{prefix}_….xlsx`, parse sheet `جدول 1`,
row `شاخص کل`. Datasets: `CPI→ts_national`, `CPI_URBAN→ts_urban`,
`CPI_RURAL→ts_rural`. Cache TTL 86400 s.

## Nobitex / Wallex

Native REST (no `ccxt`). Default exchange: Nobitex (`YfClientBuilder::crypto_exchange`).

| | Nobitex | Wallex |
|---|---|---|
| **Base** | `https://apiv2.nobitex.ir` | `https://api.wallex.ir` |
| **UDF history** | `/market/udf/history` (`BTCIRT`) | `/v1/udf/history` (`BTCTMN`) |
| **Ticker** | `/market/stats` (`btc-rls`) | `/v1/markets` |
| **Order book** | `/v3/orderbook/{PAIR}` (Rial) | `/v1/depth?symbol=` |

UDF Rial-quote bars are **Toman**; converted to Rial before `DisplayCurrency`.
Intervals: `1d`, `1h` (Python parity).

## Symbol resolution order

1. Crypto regex `^[A-Z0-9]{2,10}-(IRT|USDT|RLS)$` (no network)
2. SCI exact alias (`CPI` / `CPI_URBAN` / `CPI_RURAL`)
3. TGJU alias (`USD`, `GOLD18`, …) or bare `[a-z0-9_]+` slug
4. InsCode `^\d{10,20}$` → identity
5. ISIN `^IR[A-Z0-9]{10}$` → **not found** (no local cache port)
6. TSETMC symbol exact `lVal18AFC` (normalize); multi-hit → latest `dEven`
7. Index `lVal30` on flows 1 then 2

Normalize: NFKC; `ي→ی`, `ك→ک`, `ة→ه`; strip ZWNJ/LRM/RLM; squeeze whitespace.
