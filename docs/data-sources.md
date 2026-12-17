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

## Credentials

Most sources are public. A missing key returns `YfError::InvalidParams` and does
not fall back to another host. Keys are set on `YfClientBuilder`; they are not
read from the environment.

| Source | Key | Builder |
|--------|-----|---------|
| TSETMC, Codal, SCI, TGJU, Nobitex, Wallex | None | — |
| Binance, Coinbase, OKX, Kraken, Bybit, Bitget, KuCoin, Gate, MEXC, Bitvavo, Bitstamp, Hyperliquid, CoinGecko, DexScreener | None | — |
| `CRYPTOCAP` (`TOTAL`, `TOTAL2`, `TOTAL3`, `BTC.D`, `ETH.D`, `USDT.D`) | None | Website data-api, not the Pro API |
| Yahoo, MOEX, biquote, Polymarket, Kalshi | None | — |
| Alpaca (`ALPACA:`) | **Required** | `alpaca_credentials(key_id, secret)` → headers `APCA-API-KEY-ID` and `APCA-API-SECRET-KEY` |
| Oanda (`OANDA:`) | **Required** | `oanda_token` → `Authorization: Bearer`. Practice host (`api-fxpractice`) is the default; `oanda_practice(false)` uses `api-fxtrade` |
| CoinMarketCap gauges (`CMC:FEAR_GREED`, `CMC:ALTCOIN_SEASON`, `fear_greed`, `altcoin_season`) | **Required** | `coinmarketcap_key` → header `X-CMC_PRO_API_KEY` |

## World venues (`VENUE:SYMBOL`)

Resolved before Iranian providers. Prices stay in the venue currency (`USDT`, `USD`,
`RUB`, …). `XXX` marks a dimensionless series (dominance, probability, gauge).
Unsupported intervals return `YfError::Unsupported`. Missing keys return
`YfError::InvalidParams`. MOEX's free ISS feed is delayed 15 minutes by the exchange.

| Prefix | History | Quote | Notes |
|--------|---------|-------|-------|
| `BINANCE` | `api.binance.com/api/v3/klines`; `.P` → `fapi.binance.com/fapi/v1/klines` | `/ticker/24hr` | Order book `/depth?limit=20` (spot and USDⓈ-M). Search: `exchangeInfo` |
| `MEXC` | `api.mexc.com/api/v3/klines` | `/ticker/24hr` | |
| `BYBIT` | `api.bybit.com/v5/market/kline` (`spot` or `linear`) | `/v5/market/tickers` | Order book `/v5/market/orderbook`. Search: instruments-info |
| `BITGET` | `api.bitget.com/api/v2/spot/market/candles`; `.P` → mix `USDT-FUTURES` | spot tickers / mix ticker | One page (limit 200) |
| `OKX` | `www.okx.com/api/v5/market/history-candles` | `/market/ticker` | Search: public instruments |
| `KRAKEN` | `api.kraken.com/0/public/OHLC` | `/Ticker` | |
| `COINBASE` | `api.exchange.coinbase.com/products/{id}/candles` | `/stats` | |
| `KUCOIN` | `api.kucoin.com/api/v1/market/candles` | `/market/stats` | |
| `GATE` | `api.gateio.ws/api/v4/spot/candlesticks` | `/tickers` | |
| `BITVAVO` | `api.bitvavo.com/v2/{market}/candles` | `/ticker/24h` | |
| `BITSTAMP` | `www.bitstamp.net/api/v2/ohlc/{pair}/` | `/ticker/{pair}/` | Symbol is lowercased |
| `HYPERLIQUID` | POST `api.hyperliquid.xyz/info` `candleSnapshot` | `allMids` | |
| `COINGECKO` | `/coins/{id}/market_chart` bucketed to OHLC | `/simple/price` | Search: `/search` |
| `DEXSCREENER` | GeckoTerminal `api/v2/networks/{n}/pools/{p}/ohlcv` | DexScreener `/latest/dex/pairs/{chain}/{pair}` | Symbol is `network/pool` |
| `CRYPTOCAP` | CMC data-api `global-metrics/quotes/historical?format=chart_altcoin` | — | `TOTAL` / `TOTAL2` / `TOTAL3` / `BTC.D` / `ETH.D` / `USDT.D`. `USDT.D` uses coin id 825, convertId 2781. `TOTAL3` = total × (1 − btcDom/100 − ethDom/100) |
| `YAHOO` | `query1.finance.yahoo.com/v8/finance/chart/{symbol}` | same chart, `range=5d` | Search: `/v1/finance/search` |
| `ALPACA` | `data.alpaca.markets/v2/stocks/{sym}/bars` | `/snapshot` | Headers `apca-api-key-id` / `apca-api-secret-key` |
| `MOEX` | `iss.moex.com/iss/.../shares/securities/{sym}/candles.json` | board `TQBR` marketdata | Search: `/iss/securities.json`. Exchange-delayed |
| `OANDA` | `{practice or live}/v3/instruments/{id}/candles?price=M` | same candles, `granularity=D&count=2` | `Authorization: Bearer`. Practice host is the default |
| `BIQUOTE` | `biquote.io/api/{symbol}/ohlc` | `/api/latest` | Short history |
| `POLYMARKET` | `data-api.polymarket.com/v2/prices-history` | `clob.polymarket.com/midpoint` | Flat OHLC = probability. Search: gamma `public-search` |
| `KALSHI` | `external-api.kalshi.com/.../series/{s}/markets/{m}/candlesticks` | `/markets/{ticker}` | Symbol is `SERIES/TICKER` |
| `CMC` | Fear & Greed `/v3/fear-and-greed/historical`; Altcoin Season `/v1/altcoin-season-index/historical` | `fear_greed` / `altcoin_season` latest | Header `x-cmc_pro_api_key`. Daily only. Symbols `FEAR_GREED`, `ALTCOIN_SEASON` |

Paging stops after 40 pages, a short page, or the window start. The returned tail is
what the venue published.

## Symbol resolution order

1. `VENUE:SYMBOL` (no network) when the prefix is a world venue
2. Crypto regex `^[A-Z0-9]{2,10}-(IRT|USDT|RLS)$` (no network)
3. SCI exact alias (`CPI` / `CPI_URBAN` / `CPI_RURAL`)
4. TGJU alias (`USD`, `GOLD18`, …) or bare `[a-z0-9_]+` slug
5. InsCode `^\d{10,20}$` → identity
6. ISIN `^IR[A-Z0-9]{10}$` → **not found** (no local cache port)
7. TSETMC symbol exact `lVal18AFC` (normalize); multi-hit → latest `dEven`
8. Index `lVal30` on flows 1 then 2

Normalize: NFKC; `ي→ی`, `ك→ک`, `ة→ه`; strip ZWNJ/LRM/RLM; squeeze whitespace.
