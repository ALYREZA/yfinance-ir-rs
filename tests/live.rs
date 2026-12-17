//! Live smoke tests against real Iranian market endpoints.
//!
//! Excluded from the default offline suite (`#[ignore]`). Run with Iranian network
//! egress via `just test-live` (`YF_LIVE=1 --include-ignored`) or
//! `just test-record` (`YF_RECORD=1 --ignored`).
//!
//! Parity target: `yfinance-ir` `tests/test_live.py` for in-scope providers
//! (TSETMC, Codal, SCI, TGJU, Nobitex crypto).

mod common;

use chrono::{Timelike, Utc};
use common::live_or_record_enabled;
use rust_decimal::Decimal;
use yfinance_ir_rs::{DownloadBuilder, InstrumentKind, Interval, Range, Ticker, YfClient};

fn live_client() -> YfClient {
    YfClient::builder()
        .min_interval(std::time::Duration::from_millis(200))
        .build()
        .expect("live client")
}

fn candle_close(candle: &yfinance_ir_rs::Candle) -> Decimal {
    *candle.ohlc.close.as_decimal()
}

fn candle_volume(candle: &yfinance_ir_rs::Candle) -> Decimal {
    candle
        .volume
        .as_ref()
        .map_or(Decimal::ZERO, |v| *v.as_decimal())
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_equity_history_is_continuous_and_adjusted() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let ticker = Ticker::new(&client, "فولاد");

    let adjusted = ticker
        .history(Some(Range::Y1), Some(Interval::D1), false)
        .await
        .expect("adjusted history");
    let raw = ticker
        .history_builder()
        .range(Range::Y1)
        .interval(Interval::D1)
        .auto_adjust(false)
        .fetch()
        .await
        .expect("raw history");

    assert!(
        adjusted.len() > 100,
        "expected >100 daily bars, got {}",
        adjusted.len()
    );
    assert_eq!(adjusted.len(), raw.len());

    for window in adjusted.windows(2) {
        assert!(window[0].ts < window[1].ts, "timestamps must increase");
    }
    for candle in &adjusted {
        assert!(
            candle.ohlc.high.as_decimal() >= candle.ohlc.low.as_decimal(),
            "high < low on {}",
            candle.ts
        );
        assert!(
            candle_volume(candle) > Decimal::ZERO,
            "zero volume on {}",
            candle.ts
        );
    }

    let last_adj = adjusted.last().expect("non-empty");
    let last_raw = raw.last().expect("non-empty");
    assert_eq!(
        candle_close(last_adj),
        candle_close(last_raw),
        "newest bar is never adjusted"
    );

    let first_adj = adjusted.first().expect("non-empty");
    let first_raw = raw.first().expect("non-empty");
    assert!(
        candle_close(first_adj) < candle_close(first_raw),
        "older فولاد closes should be dividend-adjusted downward"
    );
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_equity_info_is_populated() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let info = Ticker::new(&client, "فولاد").info().await.expect("info");

    let isin = info.isin.as_deref().expect("isin");
    assert!(isin.starts_with("IR"), "isin={isin}");
    assert_eq!(info.quote_type, InstrumentKind::Equity);
    assert!(info.shares_outstanding.unwrap_or(0) > 0);
    let market_price = info.regular_market_price.expect("regularMarketPrice");
    assert!(market_price > Decimal::ZERO);
    let market_cap = info.market_cap.expect("marketCap");
    assert!(market_cap > market_price);
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_index_and_tgju_series_reach_recent_session() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    for (symbol, expect_volume_none) in [("شاخص کل", true), ("USD", true)] {
        let history = Ticker::new(&client, symbol)
            .history(Some(Range::Y1), Some(Interval::D1), false)
            .await
            .unwrap_or_else(|err| panic!("{symbol} history: {err}"));
        assert!(history.len() > 100, "{symbol}: got {} bars", history.len());
        if expect_volume_none {
            assert!(
                history.iter().all(|c| c.volume.is_none()),
                "{symbol} should have no volume"
            );
        }
        let last = history.last().expect("non-empty").ts.date_naive();
        let age = (Utc::now().date_naive() - last).num_days();
        assert!(age < 15, "{symbol} stale, last bar {last} ({age} days old)");
    }
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_crypto_pair_smoke() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let history = Ticker::new(&client, "BTC-IRT")
        .history(Some(Range::M1), Some(Interval::D1), false)
        .await
        .expect("btc history");
    assert!(history.len() > 10, "got {} bars", history.len());
    for candle in &history {
        assert!(candle.ohlc.high.as_decimal() >= candle.ohlc.low.as_decimal());
    }
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_etf_exposes_its_nav() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let info = Ticker::new(&client, "اهرم").info().await.expect("etf info");

    assert_eq!(info.quote_type, InstrumentKind::Etf);
    let nav = info.nav_price.expect("navPrice");
    assert!(nav > Decimal::ZERO);
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_orderbook_and_client_types() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let ticker = Ticker::new(&client, "فولاد");

    let book = ticker.orderbook().await.expect("orderbook");
    assert_eq!(book.levels.len(), 5);
    for level in &book.levels {
        let bid = level.bid_price.unwrap_or(Decimal::ZERO);
        let ask = level.ask_price.unwrap_or(Decimal::ZERO);
        if bid > Decimal::ZERO && ask > Decimal::ZERO {
            assert!(bid <= ask, "crossed book at level {}", level.level);
        }
    }

    let clients = ticker.client_type_history().await.expect("client types");
    assert!(
        clients.len() > 100,
        "got {} client-type days",
        clients.len()
    );

    let balanced = clients
        .iter()
        .filter(|day| {
            let buy =
                day.individual_buy_volume.unwrap_or(0) + day.institutional_buy_volume.unwrap_or(0);
            let sell = day.individual_sell_volume.unwrap_or(0)
                + day.institutional_sell_volume.unwrap_or(0);
            buy == sell
        })
        .count();
    assert!(
        balanced * 10 > clients.len() * 9,
        "buy/sell volume equality held on {balanced}/{} days (need >90%)",
        clients.len()
    );
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_codal_income_statement() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let table = Ticker::new(&client, "فولاد")
        .income_stmt(None)
        .await
        .expect("income stmt");

    assert!(!table.is_empty());
    assert_ne!(table.periods.len(), 0, "income statement has no periods");
    assert!(
        table
            .rows
            .iter()
            .any(|(_, values)| values.iter().any(Option::is_some)),
        "expected at least one non-null cell"
    );
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_codal_cash_flow_statement() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let table = Ticker::new(&client, "فولاد")
        .cashflow(None)
        .await
        .expect("cashflow");

    assert_ne!(table.periods.len(), 0, "cash-flow statement has no periods");
    assert!(
        table
            .rows
            .iter()
            .any(|(label, _)| label.contains("نقد") && label.contains("عملیاتی")),
        "expected an operating-cash-flow line item"
    );
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_option_chain_of_an_etf() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let ticker = Ticker::new(&client, "اهرم");

    let expirations = ticker.options().await.expect("options");
    assert_ne!(
        expirations.len(),
        0,
        "expected at least one option expiration"
    );
    let mut sorted = expirations.clone();
    sorted.sort_unstable();
    assert_eq!(expirations, sorted, "expirations must be nearest-first");

    let chain = ticker.option_chain(None).await.expect("option chain");
    assert_eq!(chain.calls.len(), chain.puts.len());
    assert_ne!(chain.calls.len(), 0, "expected call contracts on the chain");
    assert!(
        chain
            .calls
            .iter()
            .all(|c| c.strike.is_some_and(|s| s > Decimal::ZERO))
    );
    let underlying = chain
        .underlying
        .regular_market_price
        .expect("underlying price");
    assert!(underlying > Decimal::ZERO);
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_intraday_bars_add_up_to_the_daily_bar() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let ticker = Ticker::new(&client, "فولاد");

    let bars = ticker
        .history_builder()
        .range(Range::D5)
        .interval(Interval::I5m)
        .auto_adjust(false)
        .fetch()
        .await
        .expect("5m bars");
    let daily = ticker
        .history_builder()
        .range(Range::D5)
        .interval(Interval::D1)
        .auto_adjust(false)
        .fetch()
        .await
        .expect("daily bars");

    assert_ne!(bars.len(), 0, "expected intraday bars for فولاد over 5d");
    let tehran = chrono_tz::Asia::Tehran;
    for candle in &bars {
        let local = candle.ts.with_timezone(&tehran);
        let clock = local.hour() * 100 + local.minute();
        assert!(
            (900..=1230).contains(&clock),
            "bar outside cash session: {local}"
        );
    }

    let today = Utc::now().with_timezone(&tehran).date_naive();
    let mut intraday_volume: std::collections::BTreeMap<chrono::NaiveDate, Decimal> =
        std::collections::BTreeMap::new();
    for candle in &bars {
        let day = candle.ts.with_timezone(&tehran).date_naive();
        if day >= today {
            continue;
        }
        *intraday_volume.entry(day).or_default() += candle_volume(candle);
    }

    let finished: Vec<_> = daily
        .iter()
        .filter(|c| c.ts.with_timezone(&tehran).date_naive() < today)
        .collect();
    assert_eq!(
        intraday_volume.len(),
        finished.len(),
        "finished-day counts differ"
    );
    for candle in finished {
        let day = candle.ts.with_timezone(&tehran).date_naive();
        let expected = candle_volume(candle);
        let actual = *intraday_volume.get(&day).expect("day present");
        assert_eq!(actual, expected, "5m volume sum != daily on {day}");
    }
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_cpi_series_is_monthly_and_current() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let cpi = Ticker::new(&client, "CPI");

    let frame = cpi
        .history(Some(Range::Max), Some(Interval::D1), false)
        .await
        .expect("cpi history");
    let info = cpi.info().await.expect("cpi info");

    assert!(frame.len() > 150, "got {} CPI months", frame.len());
    for window in frame.windows(2) {
        assert!(window[0].ts < window[1].ts);
    }

    for window in frame.windows(2) {
        let prev = candle_close(&window[0]);
        let curr = candle_close(&window[1]);
        let drop = prev - curr;
        assert!(
            drop < prev * Decimal::new(5, 1),
            "CPI drop >50% between {} and {}",
            window[0].ts.date_naive(),
            window[1].ts.date_naive()
        );
    }

    let last = frame.last().expect("non-empty").ts.date_naive();
    let age = (Utc::now().date_naive() - last).num_days();
    assert!(age < 120, "CPI stale, last period {last}");

    assert_eq!(info.base_year, Some(1400));
    let annual = info.annual_inflation.expect("annualInflation");
    assert!(annual > Decimal::ZERO && annual < Decimal::from(300));

    let rural = Ticker::new(&client, "CPI_RURAL")
        .history(Some(Range::Y2), Some(Interval::D1), false)
        .await
        .expect("rural cpi");
    assert_ne!(rural.len(), 0, "CPI_RURAL returned no monthly observations");
}

#[tokio::test]
#[ignore = "live Iranian market APIs (YF_LIVE=1 / YF_RECORD=1)"]
async fn live_download_two_symbols() {
    if !live_or_record_enabled() {
        return;
    }

    let client = live_client();
    let response = DownloadBuilder::new(&client)
        .symbols(["فولاد", "فملی"])
        .range(Range::M1)
        .run()
        .await
        .expect("download");

    assert!(response.failures.is_empty(), "{:?}", response.failures);
    assert_eq!(response.entries.len(), 2);
    for entry in &response.entries {
        assert!(
            !entry.history.candles.is_empty(),
            "{} returned no candles",
            entry.symbol
        );
        assert!(
            entry
                .history
                .candles
                .iter()
                .any(|c| candle_close(c) > Decimal::ZERO),
            "{} has no positive close",
            entry.symbol
        );
    }
}
