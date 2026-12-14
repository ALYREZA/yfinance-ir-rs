//! TSETMC outputs compared against golden outputs of the Python reference
//! (`scripts/python_golden.py`, `yfinance-ir` commit 6e9f039) on identical fixtures.

mod common;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use common::{
    AHROM_SYMBOL, FOLAD_SYMBOL, TEDPIX_NAME, assert_close, dec, int, load_golden, mock_ahrom,
    mock_folad, mock_tedpix, setup_client,
};
use httpmock::MockServer;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;
use yfinance_ir_rs::{
    Action, HistoryBuilder, HistoryResponse, InstrumentKind, Interval, Range, Ticker,
};

fn golden_dates(golden: &Value) -> Vec<NaiveDate> {
    golden["index"]
        .as_array()
        .expect("index")
        .iter()
        .map(|v| NaiveDate::parse_from_str(&v.as_str().expect("date")[..10], "%Y-%m-%d").unwrap())
        .collect()
}

fn column<'a>(golden: &'a Value, name: &str) -> &'a Vec<Value> {
    golden["columns"][name]
        .as_array()
        .unwrap_or_else(|| panic!("golden column {name}"))
}

fn actions_by_day(actions: &[Action]) -> BTreeMap<NaiveDate, (f64, f64)> {
    let mut out: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
    for action in actions {
        match action {
            Action::Dividend { date, amount } => {
                out.entry(*date).or_default().0 = amount.amount().to_f64().unwrap();
            }
            Action::Split {
                date,
                numerator,
                denominator,
            } => {
                out.entry(*date).or_default().1 =
                    f64::from(numerator.get()) / f64::from(denominator.get());
            }
            _ => {}
        }
    }
    out
}

fn assert_history_matches(name: &str, response: &HistoryResponse, golden: &Value, adjusted: bool) {
    let dates = golden_dates(golden);
    let rust_dates: Vec<NaiveDate> = response.candles.iter().map(|c| c.ts.date_naive()).collect();
    assert_eq!(rust_dates, dates, "{name}: bar dates");

    let actions = actions_by_day(&response.actions);
    for (i, candle) in response.candles.iter().enumerate() {
        let at = |field: &str| format!("{name}[{}].{field}", dates[i]);
        let f = |p: &yfinance_ir_rs::PriceAmount| p.as_decimal().to_f64();
        assert_close(
            &at("Open"),
            f(&candle.ohlc.open),
            &column(golden, "Open")[i],
        );
        assert_close(
            &at("High"),
            f(&candle.ohlc.high),
            &column(golden, "High")[i],
        );
        assert_close(&at("Low"), f(&candle.ohlc.low), &column(golden, "Low")[i]);
        assert_close(
            &at("Close"),
            f(&candle.ohlc.close),
            &column(golden, "Close")[i],
        );
        let volume = candle.volume.as_ref().and_then(|v| v.as_decimal().to_f64());
        assert_close(&at("Volume"), volume, &column(golden, "Volume")[i]);
        if !adjusted {
            let raw = candle.close_unadj.as_ref().and_then(f);
            assert_close(&at("close_unadj"), raw, &column(golden, "Close")[i]);
        }
        let (div, split) = actions.get(&dates[i]).copied().unwrap_or_default();
        assert_close(&at("Dividends"), Some(div), &column(golden, "Dividends")[i]);
        assert_close(
            &at("Stock Splits"),
            Some(split),
            &column(golden, "Stock Splits")[i],
        );
    }
}

#[tokio::test]
async fn folad_daily_history_matches_python() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    for (adjusted, golden) in [
        (true, "folad_history_adjusted"),
        (false, "folad_history_raw"),
    ] {
        let response = HistoryBuilder::new(&client, FOLAD_SYMBOL)
            .range(Range::Max)
            .auto_adjust(adjusted)
            .actions(true)
            .fetch_full()
            .await
            .expect("history");
        assert_history_matches(golden, &response, &load_golden(golden), adjusted);
    }
}

#[tokio::test]
async fn folad_actions_match_python() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let actions = Ticker::new(&client, FOLAD_SYMBOL)
        .actions(None)
        .await
        .expect("actions");
    let golden = load_golden("folad_actions");
    let dates = golden_dates(&golden);
    let by_day = actions_by_day(&actions);
    assert_eq!(by_day.keys().copied().collect::<Vec<_>>(), dates);
    for (i, day) in dates.iter().enumerate() {
        let (div, split) = by_day[day];
        assert_close(
            &format!("{day} Dividends"),
            Some(div),
            &column(&golden, "Dividends")[i],
        );
        assert_close(
            &format!("{day} Stock Splits"),
            Some(split),
            &column(&golden, "Stock Splits")[i],
        );
    }
}

#[tokio::test]
async fn folad_info_matches_python() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);

    let info = ticker.info().await.expect("info");
    let g = load_golden("folad_info");

    assert_eq!(info.symbol, g["symbol"]);
    assert_eq!(info.long_name.as_deref(), g["longName"].as_str());
    assert_eq!(info.isin.as_deref(), g["isin"].as_str());
    assert_eq!(info.ins_code.as_deref(), g["insCode"].as_str());
    assert_eq!(info.quote_type, InstrumentKind::Equity);
    assert_eq!(info.exchange.as_deref(), g["exchange"].as_str());
    assert_eq!(info.market.as_deref(), g["market"].as_str());
    assert_eq!(info.sector.as_deref(), g["sector"].as_str());
    assert_eq!(info.industry.as_deref(), g["industry"].as_str());
    assert_eq!(
        info.currency.as_ref().map(yfinance_ir_rs::Currency::code),
        g["currency"].as_str()
    );
    for (key, value) in [
        ("sharesOutstanding", int(info.shares_outstanding)),
        ("trailingEps", dec(info.trailing_eps)),
        ("sectorPE", dec(info.sector_pe)),
        ("trailingPE", dec(info.trailing_pe)),
        ("baseVolume", int(info.base_volume)),
        ("regularMarketPrice", dec(info.regular_market_price)),
        ("previousClose", dec(info.previous_close)),
        ("open", dec(info.open)),
        ("dayHigh", dec(info.day_high)),
        ("dayLow", dec(info.day_low)),
        ("close", dec(info.close)),
        ("volume", int(info.volume)),
        ("averageVolume", dec(info.average_volume)),
        ("tradeCount", int(info.trade_count)),
        ("tradeValue", dec(info.trade_value)),
        ("marketCap", dec(info.market_cap)),
        ("fiftyTwoWeekLow", dec(info.fifty_two_week_low)),
        ("fiftyTwoWeekHigh", dec(info.fifty_two_week_high)),
    ] {
        assert_close(key, value, &g[key]);
    }
    assert_eq!(
        info.under_supervision,
        g["underSupervision"].as_i64(),
        "underSupervision"
    );
    assert_eq!(
        info.last_trade_date.map(|d| d.to_string()).as_deref(),
        g["lastTradeDate"].as_str()
    );
    assert_eq!(
        info.last_trade_time.map(|t| t.format("%H%M%S").to_string()),
        g["lastTradeTime"].as_i64().map(|t| format!("{t:06}"))
    );
    assert_eq!(
        info.market_state
            .map(|s| format!("{s:?}").to_uppercase())
            .as_deref(),
        g["marketState"].as_str()
    );

    let fast = ticker.fast_info().await.expect("fast info");
    assert_eq!(fast.last_price, info.regular_market_price);
    assert_eq!(fast.market_cap, info.market_cap);

    let quote = ticker.quote().await.expect("quote");
    assert_eq!(quote.regular_market_price, info.regular_market_price);
    assert_eq!(quote.previous_close, info.previous_close);
    assert_eq!(quote.trade_count, info.trade_count);
}

#[tokio::test]
async fn folad_market_extras_match_python() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, FOLAD_SYMBOL);

    let book = ticker.orderbook().await.expect("orderbook");
    let g = load_golden("folad_orderbook");
    assert_eq!(book.levels.len(), g["index"].as_array().unwrap().len());
    for (i, level) in book.levels.iter().enumerate() {
        assert_eq!(Some(u64::from(level.level)), g["index"][i].as_u64());
        assert_close(
            "bid_count",
            int(level.bid_count),
            &column(&g, "bid_count")[i],
        );
        assert_close(
            "bid_volume",
            int(level.bid_volume),
            &column(&g, "bid_volume")[i],
        );
        assert_close(
            "bid_price",
            dec(level.bid_price),
            &column(&g, "bid_price")[i],
        );
        assert_close(
            "ask_price",
            dec(level.ask_price),
            &column(&g, "ask_price")[i],
        );
        assert_close(
            "ask_volume",
            int(level.ask_volume),
            &column(&g, "ask_volume")[i],
        );
        assert_close(
            "ask_count",
            int(level.ask_count),
            &column(&g, "ask_count")[i],
        );
    }

    let types = ticker.client_types().await.expect("client types");
    let g = load_golden("folad_client_types");
    assert_eq!(types.date, golden_dates(&g).first().copied());
    for (key, value) in [
        ("individual_buy_count", types.individual_buy_count),
        ("institutional_buy_count", types.institutional_buy_count),
        ("individual_sell_count", types.individual_sell_count),
        ("institutional_sell_count", types.institutional_sell_count),
        ("individual_buy_volume", types.individual_buy_volume),
        ("institutional_buy_volume", types.institutional_buy_volume),
        ("individual_sell_volume", types.individual_sell_volume),
        ("institutional_sell_volume", types.institutional_sell_volume),
    ] {
        assert_close(key, int(value), &column(&g, key)[0]);
    }

    let history = ticker
        .client_type_history()
        .await
        .expect("client type history");
    let g = load_golden("folad_client_type_history");
    assert_eq!(
        history.iter().map(|d| d.date).collect::<Vec<_>>(),
        golden_dates(&g)
    );
    for (i, day) in history.iter().enumerate() {
        for (key, value) in [
            ("individual_buy_count", int(day.individual_buy_count)),
            (
                "institutional_sell_count",
                int(day.institutional_sell_count),
            ),
            ("individual_buy_volume", int(day.individual_buy_volume)),
            (
                "institutional_sell_volume",
                int(day.institutional_sell_volume),
            ),
            ("individual_buy_value", dec(day.individual_buy_value)),
            ("institutional_buy_value", dec(day.institutional_buy_value)),
            ("individual_sell_value", dec(day.individual_sell_value)),
            (
                "institutional_sell_value",
                dec(day.institutional_sell_value),
            ),
        ] {
            assert_close(key, value, &column(&g, key)[i]);
        }
    }

    let holders = ticker.major_holders().await.expect("major holders");
    let g = load_golden("folad_major_holders");
    assert_eq!(holders.len(), g["index"].as_array().unwrap().len());
    for (i, holder) in holders.iter().enumerate() {
        assert_eq!(
            Some(holder.holder.as_str()),
            column(&g, "holder")[i].as_str()
        );
        assert_close("shares", int(holder.shares), &column(&g, "shares")[i]);
        assert_close("percent", dec(holder.percent), &column(&g, "percent")[i]);
        assert_close("change", dec(holder.change), &column(&g, "change")[i]);
    }
}

#[tokio::test]
async fn ahrom_options_and_nav_match_python() {
    let server = MockServer::start();
    mock_ahrom(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, AHROM_SYMBOL);
    let g = load_golden("ahrom_options");

    let expirations = ticker.options().await.expect("options");
    let expected: Vec<i64> = g["expirations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            NaiveDate::parse_from_str(d.as_str().unwrap(), "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        })
        .collect();
    assert_eq!(expirations, expected);

    let chain = ticker
        .option_chain(expirations.last().copied())
        .await
        .expect("option chain");
    let by_date = ticker
        .option_chain_on(g["expirations"][2].as_str().unwrap())
        .await
        .expect("option chain by date");
    assert_eq!(chain.calls.len(), by_date.calls.len());

    for (legs, side) in [(&chain.calls, "calls"), (&chain.puts, "puts")] {
        let gs = &g[side];
        assert_eq!(legs.len(), gs["index"].as_array().unwrap().len(), "{side}");
        for (i, c) in legs.iter().enumerate() {
            assert_eq!(
                Some(c.contract_symbol.as_str()),
                column(gs, "contractSymbol")[i].as_str()
            );
            assert_eq!(Some(c.ins_code.as_str()), column(gs, "insCode")[i].as_str());
            assert_eq!(Some(c.in_the_money), column(gs, "inTheMoney")[i].as_bool());
            for (key, value) in [
                ("strike", dec(c.strike)),
                ("lastPrice", dec(c.last_price)),
                ("close", dec(c.close)),
                ("previousClose", dec(c.previous_close)),
                ("bid", dec(c.bid)),
                ("ask", dec(c.ask)),
                ("bidSize", int(c.bid_size)),
                ("askSize", int(c.ask_size)),
                ("change", dec(c.change)),
                ("percentChange", dec(c.percent_change)),
                ("volume", int(c.volume)),
                ("value", dec(c.value)),
                ("openInterest", int(c.open_interest)),
                ("contractSize", int(c.contract_size)),
            ] {
                assert_close(&format!("{side}[{i}].{key}"), value, &column(gs, key)[i]);
            }
        }
    }
    let u = &g["underlying"];
    assert_eq!(chain.underlying.ins_code, u["insCode"].as_str().unwrap());
    assert_close(
        "underlying.price",
        dec(chain.underlying.regular_market_price),
        &u["regularMarketPrice"],
    );
    assert_close("underlying.close", dec(chain.underlying.close), &u["close"]);
    assert_close(
        "underlying.prev",
        dec(chain.underlying.previous_close),
        &u["previousClose"],
    );

    let info = ticker.info().await.expect("etf info");
    let g = load_golden("ahrom_info");
    assert_eq!(info.quote_type, InstrumentKind::Etf);
    assert_eq!(info.long_name.as_deref(), g["longName"].as_str());
    assert_close("navPrice", dec(info.nav_price), &g["navPrice"]);
    assert_close(
        "navRedemption",
        dec(info.nav_redemption),
        &g["navRedemption"],
    );
    assert_close(
        "navSubscription",
        dec(info.nav_subscription),
        &g["navSubscription"],
    );
    assert_eq!(
        info.nav_date.map(|d| d.to_string()).as_deref(),
        g["navDate"].as_str()
    );
}

#[tokio::test]
async fn tedpix_history_and_info_match_python() {
    let server = MockServer::start();
    mock_tedpix(&server);
    let client = setup_client(&server);
    let ticker = Ticker::new(&client, TEDPIX_NAME);

    let response = HistoryBuilder::new(&client, TEDPIX_NAME)
        .range(Range::Max)
        .actions(true)
        .fetch_full()
        .await
        .expect("index history");
    assert_history_matches(
        "tedpix_history",
        &response,
        &load_golden("tedpix_history"),
        true,
    );
    assert!(response.candles.iter().all(|c| c.currency.code() == "XXX"));

    let info = ticker.info().await.expect("index info");
    let g = load_golden("tedpix_info");
    assert_eq!(info.quote_type, InstrumentKind::Index);
    assert_eq!(info.ins_code.as_deref(), g["insCode"].as_str());
    assert!(info.currency.is_none());
    for (key, value) in [
        ("regularMarketPrice", dec(info.regular_market_price)),
        ("dayHigh", dec(info.day_high)),
        ("dayLow", dec(info.day_low)),
        ("changePercent", dec(info.change_percent)),
        ("change", dec(info.change)),
    ] {
        assert_close(key, value, &g[key]);
    }

    let err = HistoryBuilder::new(&client, TEDPIX_NAME)
        .interval(Interval::I5m)
        .fetch()
        .await
        .expect_err("indices have no intraday trades");
    assert!(
        matches!(err, yfinance_ir_rs::YfError::Unsupported(_)),
        "{err:?}"
    );
}
