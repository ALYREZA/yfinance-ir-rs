# yfinance-ir-rs

Async-first Rust client for Iranian financial markets.

Ports the behavior of [`yfinance-ir`](https://github.com/Fazel94/yfinance-ir/) while matching the
public API shape of [`yfinance-rs`](https://github.com/gramistella/yfinance-rs).

> Status: pre-1.0 (`0.6.0`). Covers TSETMC (daily / intraday / index history,
> quotes, info, order book, client types, holders, options, news), Codal financial
> statements, SCI CPI, TGJU FX/gold/coin, Nobitex/Wallex crypto pairs, and
> `VENUE:SYMBOL` world markets (crypto exchanges, Yahoo/Alpaca, MOEX, Oanda,
> biquote, prediction markets, crypto-cap charts, and CoinMarketCap gauges).
> Also includes yfinance-rs-shaped DX helpers (HTTP cache, `CallOptions`,
> diagnostics, batch quotes, `back_adjust`, optional `dataframe` / `tracing`).
> See [`docs/compatibility.md`](docs/compatibility.md).

## Quick start

```rust,no_run
use yfinance_ir_rs::{Interval, Range, Ticker, YfClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = YfClient::default();
    let ticker = Ticker::new(&client, "فولاد");
    let history = ticker
        .history(Some(Range::M6), Some(Interval::D1), false)
        .await?;
    if let Some(last) = history.last() {
        println!("{} close={}", last.ts.date_naive(), last.ohlc.close);
    }
    Ok(())
}
```

## TGJU and crypto

FX / gold / coin series use TGJU aliases (`USD`, `EUR`, `GOLD18`, `COIN`, …).
Crypto pairs use `BASE-QUOTE` grammar (`BTC-IRT`, `ETH-USDT`). Nobitex is the
default exchange; switch with `YfClientBuilder::crypto_exchange`:

```rust,no_run
use yfinance_ir_rs::{CryptoExchange, Interval, Range, Ticker, YfClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = YfClient::builder()
        .crypto_exchange(CryptoExchange::Wallex)
        .build()?;

    let usd = Ticker::new(&client, "USD")
        .history(Some(Range::Y1), Some(Interval::D1), false)
        .await?;
    let btc = Ticker::new(&client, "BTC-IRT")
        .history(Some(Range::M1), Some(Interval::D1), false)
        .await?;
    let _ = (usd, btc);
    Ok(())
}
```

Provider endpoints and units (Rial vs Toman) are documented in
[`docs/data-sources.md`](docs/data-sources.md).

## World markets

Prefix the venue so these symbols do not collide with TSETMC names:

```rust,no_run
use yfinance_ir_rs::{Interval, Range, Ticker, YfClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = YfClient::builder()
        .alpaca_credentials("key-id", "secret")
        .oanda_token("practice-token")
        .coinmarketcap_key("cmc-key")
        .build()?;
    let btc = Ticker::new(&client, "BINANCE:BTCUSDT.P")
        .history(Some(Range::D5), Some(Interval::I1h), false)
        .await?;
    let cap = Ticker::new(&client, "CRYPTOCAP:TOTAL")
        .history(Some(Range::M1), Some(Interval::D1), false)
        .await?;
    let _ = (btc, cap);
    Ok(())
}
```

Prices stay in the venue currency. MOEX's free feed is delayed 15 minutes by the
exchange. A venue that does not publish the requested interval returns
`YfError::Unsupported`.

### Which sources need a token

| Source | Token |
|--------|--------|
| TSETMC, Codal, SCI, TGJU, Nobitex, Wallex | None |
| Binance, Coinbase, OKX, Kraken, Bybit, Bitget, KuCoin, Gate.io, MEXC, Bitvavo, Bitstamp, Hyperliquid, CoinGecko, DexScreener, crypto-cap charts, Yahoo, MOEX, biquote, Polymarket, Kalshi | None |
| Alpaca | `YfClientBuilder::alpaca_credentials` (key id and secret) |
| Oanda | `YfClientBuilder::oanda_token` (practice host unless `oanda_practice(false)`) |
| Fear & Greed and Altcoin Season | `YfClientBuilder::coinmarketcap_key` |

Crypto-cap charts (`CRYPTOCAP:TOTAL` and the dominance series) do not use the
CoinMarketCap key. A missing key returns `YfError::InvalidParams`.

## News dates

`Ticker::news()` returns `paft::NewsArticle` values. Each article’s
`published_at` is a `DateTime<Utc>` built as follows:

| Kind | Source fields | Result |
|------|---------------|--------|
| Codal filing | `publishDateTime_Gregorian`, else `publishDateTime_DEven` | Gregorian wall time (or midnight on `dEven`) |
| Supervisor message | `dEven` + `hEven` (`HHMMSS`) | Session date and clock |

Those upstream values are Tehran civil times without an offset; the crate stores
the same Y-M-D H:M:S under the `Utc` timezone label (no IRST→UTC shift yet).
`CalendarPref` does not affect news. Details:
[docs/data-sources.md § News dates](docs/data-sources.md#news-dates).

## Documentation

- [Compatibility matrix](docs/compatibility.md)
- [Data sources](docs/data-sources.md) (including [news dates](docs/data-sources.md#news-dates))
- [Architecture](docs/architecture.md)
- [Agent / contributor spec](AGENTS.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## Development

Requires [Just](https://github.com/casey/just). Common commands:

```bash
just fmt
just lint
just test-offline
just check          # fmt + lint + offline tests + minimal tests + doc
```

Live / fixture recording (`just test-live`, `just test-record`) needs Iranian
network egress for most providers and is not part of default CI.

## License

MIT — see [LICENSE](LICENSE).
