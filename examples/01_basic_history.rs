//! Basic TSETMC daily history fetch.
//!
//! ```bash
//! cargo run --example 01_basic_history
//! ```

use yfinance_ir_rs::{Interval, Range, Ticker, YfClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = YfClient::default();
    let ticker = Ticker::new(&client, "فولاد");
    let history = ticker
        .history(Some(Range::M6), Some(Interval::D1), false)
        .await?;

    println!("{} bars for {}", history.len(), ticker.symbol());
    if let Some(last) = history.last() {
        println!(
            "latest {} close={} volume={:?}",
            last.ts.date_naive(),
            last.ohlc.close,
            last.volume
        );
    }
    Ok(())
}
