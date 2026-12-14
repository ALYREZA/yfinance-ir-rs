//! Display-currency preferences: Toman (`IRT`) is Rial ÷ 10 with exact decimal arithmetic;
//! dimensionless series (indices, CPI) are never scaled.

mod common;

use common::{
    FOLAD_SYMBOL, TEDPIX_NAME, mock_folad, mock_tedpix, setup_client, setup_client_with_currency,
};
use httpmock::MockServer;
use rust_decimal::Decimal;
use yfinance_ir_rs::{
    Action, Candle, Currency, DisplayCurrency, DownloadBuilder, HistoryBuilder, Range, Ticker,
    YfError,
};

fn irt() -> Currency {
    Currency::other("IRT").expect("IRT code")
}

fn assert_tenth(rial: &[Candle], toman: &[Candle]) {
    assert_eq!(rial.len(), toman.len());
    assert_ne!(rial.len(), 0);
    for (r, t) in rial.iter().zip(toman) {
        assert_eq!(r.ts, t.ts);
        assert_eq!(r.currency.code(), "IRR");
        assert_eq!(t.currency.code(), "IRT");
        for (rp, tp) in [
            (&r.ohlc.open, &t.ohlc.open),
            (&r.ohlc.high, &t.ohlc.high),
            (&r.ohlc.low, &t.ohlc.low),
            (&r.ohlc.close, &t.ohlc.close),
        ] {
            assert_eq!(*rp.as_decimal() / Decimal::TEN, *tp.as_decimal());
        }
        assert_eq!(r.volume, t.volume, "volume is a share count, never scaled");
    }
}

async fn history(client: &yfinance_ir_rs::YfClient, currency: Option<Currency>) -> Vec<Candle> {
    let mut builder = HistoryBuilder::new(client, FOLAD_SYMBOL)
        .range(Range::Max)
        .auto_adjust(false);
    if let Some(currency) = currency {
        builder = builder.currency(currency);
    }
    builder.fetch().await.expect("history")
}

#[tokio::test]
async fn client_preference_and_builder_override_scale_history_by_ten() {
    let server = MockServer::start();
    mock_folad(&server);
    let rial_client = setup_client(&server);
    let toman_client = setup_client_with_currency(&server, DisplayCurrency::Irt);

    let rial = history(&rial_client, None).await;
    assert_tenth(&rial, &history(&toman_client, None).await);
    assert_tenth(&rial, &history(&rial_client, Some(irt())).await);

    let back_to_rial = history(&toman_client, Some(Currency::try_from_str("IRR").unwrap())).await;
    assert_eq!(rial, back_to_rial);
}

#[tokio::test]
async fn quote_info_book_and_dividends_follow_the_preference() {
    let server = MockServer::start();
    mock_folad(&server);
    let rial = Ticker::new(&setup_client(&server), FOLAD_SYMBOL);
    let toman = Ticker::new(
        &setup_client_with_currency(&server, DisplayCurrency::Irt),
        FOLAD_SYMBOL,
    );
    let tenth = |v: Option<Decimal>| v.map(|d| (d / Decimal::TEN).normalize());
    let same = |v: Option<Decimal>| v.map(|d| d.normalize());

    let (rq, tq) = (rial.quote().await.unwrap(), toman.quote().await.unwrap());
    assert_eq!(tq.currency.as_ref().map(Currency::code), Some("IRT"));
    assert_eq!(rq.regular_market_price, Some(Decimal::from(3220)));
    assert_eq!(
        same(tq.regular_market_price),
        tenth(rq.regular_market_price)
    );
    assert_eq!(same(tq.previous_close), tenth(rq.previous_close));
    assert_eq!(same(tq.trade_value), tenth(rq.trade_value));
    assert_eq!(tq.volume, rq.volume);

    let (ri, ti) = (rial.info().await.unwrap(), toman.info().await.unwrap());
    assert_eq!(same(ti.market_cap), tenth(ri.market_cap));
    assert_eq!(same(ti.trailing_eps), tenth(ri.trailing_eps));
    assert_eq!(ti.trailing_pe, ri.trailing_pe, "a ratio is unit-free");
    assert_eq!(ti.shares_outstanding, ri.shares_outstanding);

    let (rb, tb) = (
        rial.orderbook().await.unwrap(),
        toman.orderbook().await.unwrap(),
    );
    assert_eq!(tb.currency.code(), "IRT");
    for (r, t) in rb.levels.iter().zip(&tb.levels) {
        assert_eq!(same(t.bid_price), tenth(r.bid_price));
        assert_eq!(same(t.ask_price), tenth(r.ask_price));
        assert_eq!(t.bid_volume, r.bid_volume);
    }

    let (ra, ta) = (
        rial.actions(None).await.unwrap(),
        toman.actions(None).await.unwrap(),
    );
    assert_eq!(ra.len(), ta.len());
    for (r, t) in ra.iter().zip(&ta) {
        match (r, t) {
            (Action::Dividend { amount: r, .. }, Action::Dividend { amount: t, .. }) => {
                assert_eq!(t.currency().code(), "IRT");
                assert_eq!(
                    (r.amount() / Decimal::TEN).normalize(),
                    t.amount().normalize()
                );
            }
            (Action::Split { .. }, Action::Split { .. }) => assert_eq!(r, t),
            other => panic!("action mismatch: {other:?}"),
        }
    }
}

#[tokio::test]
async fn index_levels_are_never_scaled() {
    let server = MockServer::start();
    mock_tedpix(&server);
    let rial = setup_client(&server);
    let toman = setup_client_with_currency(&server, DisplayCurrency::Irt);

    let fetch = |client| async move {
        HistoryBuilder::new(&client, TEDPIX_NAME)
            .range(Range::Max)
            .fetch()
            .await
            .expect("index history")
    };
    let (r, t) = (fetch(rial).await, fetch(toman).await);
    assert_eq!(r, t);
    assert!(t.iter().all(|c| c.currency.code() == "XXX"));
}

#[tokio::test]
async fn foreign_display_currencies_are_rejected() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);
    let usd = Currency::try_from_str("USD").unwrap();

    let err = HistoryBuilder::new(&client, FOLAD_SYMBOL)
        .currency(usd.clone())
        .fetch()
        .await
        .expect_err("USD is not a display unit");
    assert!(matches!(err, YfError::InvalidParams(_)), "{err:?}");

    let err = Ticker::new(&client, FOLAD_SYMBOL)
        .income_stmt(Some(usd))
        .await
        .expect_err("USD is not a display unit");
    assert!(matches!(err, YfError::InvalidParams(_)), "{err:?}");
}

#[tokio::test]
async fn download_builder_applies_the_currency_override() {
    let server = MockServer::start();
    mock_folad(&server);
    let client = setup_client(&server);

    let response = DownloadBuilder::new(&client)
        .symbols([FOLAD_SYMBOL])
        .range(Range::Max)
        .auto_adjust(false)
        .currency(irt())
        .run()
        .await
        .expect("download");
    let toman = &response.get(FOLAD_SYMBOL).expect("entry").candles;
    assert_tenth(&history(&client, None).await, toman);
}
