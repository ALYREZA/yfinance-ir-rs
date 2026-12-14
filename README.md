# yfinance-ir-rs

Async-first Rust client for Iranian financial markets.

Ports the behavior of [`yfinance-ir`](https://github.com/Fazel94/yfinance-ir/) while matching the
public API shape of [`yfinance-rs`](https://github.com/gramistella/yfinance-rs).

> Status: early `0.2.0`. Covers TSETMC daily history (resolve → adjust → candles)
> and `Ticker::news` (Codal + supervisor messages). See
> [`docs/compatibility.md`](docs/compatibility.md).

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

## Documentation

- [Compatibility matrix](docs/compatibility.md)
- [Data sources](docs/data-sources.md)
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
