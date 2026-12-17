//! High-level single-symbol façade.

use paft::market::Action;
use paft::market::news::NewsArticle;
use paft::market::requests::history::{Interval, Range};
use paft::market::responses::history::Candle;
use paft::money::Currency;

use paft::market::responses::history::HistoryMeta;
use rust_decimal::Decimal;

use crate::core::prefs::DisplayCurrency;
use crate::core::{
    CallOptions, YfClient, YfError, YfResponse, parse_date, resolve_display_currency,
    with_call_options,
};
use crate::fundamentals::{self, Statement, StatementTable};
use crate::history::HistoryBuilder;
use crate::history::adjust::{actions_by_ex_date, corporate_events};
use crate::market::{self, ClientTypeDay, ClientTypes, MajorHolder, OptionChain, OrderBook};
use crate::news::NewsBuilder;
use crate::quote::{self, FastInfo, Info, Quote};
use crate::resolve::{InstrumentKind, ResolvedInstrument, resolve};

/// High-level interface for one market symbol.
///
/// Iranian symbols resolve to TSETMC, SCI, TGJU, or a local crypto pair. International
/// symbols use a `VENUE:SYMBOL` prefix (`BINANCE:BTCUSDT`, `YAHOO:AAPL`,
/// `CRYPTOCAP:TOTAL`). Iranian display-currency scaling does not apply to those venues.
///
/// ```no_run
/// use yfinance_ir_rs::{Range, Ticker, YfClient};
///
/// # async fn run() -> Result<(), yfinance_ir_rs::YfError> {
/// let client = YfClient::default();
/// let ticker = Ticker::new(&client, "فولاد");
/// let quote = ticker.quote().await?;
/// let info = ticker.info().await?;
/// let actions = ticker.actions(Some(Range::Y5)).await?;
/// let income = ticker.income_stmt(None).await?;
/// # let _ = (quote, info, actions, income);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct Ticker {
    client: YfClient,
    symbol: String,
    options: CallOptions,
}

impl Ticker {
    /// Bind a symbol to a shared [`YfClient`].
    #[must_use]
    pub fn new(client: &YfClient, symbol: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            symbol: symbol.into(),
            options: CallOptions::default(),
        }
    }

    crate::core::impl_call_option_setters!();

    /// Symbol string supplied at construction.
    #[must_use]
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// Resolve the symbol to its provider instrument.
    ///
    /// # Errors
    /// Same as [`crate::resolve()`].
    pub async fn instrument(&self) -> Result<ResolvedInstrument, YfError> {
        with_call_options(self.options.clone(), || async {
            resolve(&self.client, &self.symbol).await
        })
        .await
    }

    fn display(&self) -> DisplayCurrency {
        self.client.display_currency()
    }

    /// Start a fluent history builder for this ticker (inherits call options).
    #[must_use]
    pub fn history_builder(&self) -> HistoryBuilder {
        HistoryBuilder::new(&self.client, self.symbol.clone()).with_options(self.options.clone())
    }

    /// Fetch history candles.
    ///
    /// The `prepost` flag is accepted for API compatibility with `yfinance-rs`
    /// and is ignored for Iranian cash markets (no extended-hours session).
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures from [`HistoryBuilder`].
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), err, fields(symbol = %self.symbol)))]
    pub async fn history(
        &self,
        range: Option<Range>,
        interval: Option<Interval>,
        prepost: bool,
    ) -> Result<Vec<Candle>, YfError> {
        Ok(self
            .history_with_diagnostics(range, interval, prepost)
            .await?
            .into_data())
    }

    /// Fetch history candles with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::history`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn history_with_diagnostics(
        &self,
        range: Option<Range>,
        interval: Option<Interval>,
        prepost: bool,
    ) -> Result<YfResponse<Vec<Candle>>, YfError> {
        let _ = prepost;
        let mut builder = self.history_builder();
        if let Some(range) = range {
            builder = builder.range(range);
        }
        if let Some(interval) = interval {
            builder = builder.interval(interval);
        }
        builder.fetch_with_diagnostics().await
    }

    /// History metadata (timezone / UTC offset) for the requested range.
    ///
    /// # Errors
    /// Propagates resolve, transport, and mapping failures from [`HistoryBuilder`].
    pub async fn get_history_metadata(
        &self,
        range: Option<Range>,
    ) -> Result<Option<HistoryMeta>, YfError> {
        let mut builder = self.history_builder();
        if let Some(range) = range {
            builder = builder.range(range);
        }
        Ok(builder.fetch_full().await?.meta)
    }

    /// Latest session snapshot.
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for providers without quotes, or transport errors.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), err, fields(symbol = %self.symbol)))]
    pub async fn quote(&self) -> Result<Quote, YfError> {
        Ok(self.quote_with_diagnostics().await?.into_data())
    }

    /// Latest session snapshot with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::quote`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn quote_with_diagnostics(&self) -> Result<YfResponse<Quote>, YfError> {
        with_call_options(self.options.clone(), || async {
            let instrument = resolve(&self.client, &self.symbol).await?;
            let quote = quote::fetch_quote(&self.client, &instrument, self.display()).await?;
            Ok(YfResponse::new(quote, crate::core::YfDiagnostics::new()))
        })
        .await
    }

    /// Instrument info (Python `Ticker.info` keys).
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for providers without info, or transport errors.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), err, fields(symbol = %self.symbol)))]
    pub async fn info(&self) -> Result<Info, YfError> {
        Ok(self.info_with_diagnostics().await?.into_data())
    }

    /// Instrument info with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::info`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn info_with_diagnostics(&self) -> Result<YfResponse<Info>, YfError> {
        with_call_options(self.options.clone(), || async {
            let instrument = resolve(&self.client, &self.symbol).await?;
            let info = quote::fetch_info(&self.client, &instrument, self.display()).await?;
            Ok(YfResponse::new(info, crate::core::YfDiagnostics::new()))
        })
        .await
    }

    /// Lightweight subset of [`Ticker::info`].
    ///
    /// # Errors
    /// Same as [`Ticker::info`].
    pub async fn fast_info(&self) -> Result<FastInfo, YfError> {
        Ok(self.info().await?.to_fast_info())
    }

    /// Dividends and stock splits keyed by ex-date, oldest first.
    ///
    /// `range` limits ex-dates to a lookback window (`None` = all). Instruments
    /// without corporate actions (indices, CPI) return an empty list.
    ///
    /// # Errors
    /// Propagates resolve and transport failures.
    pub async fn actions(&self, range: Option<Range>) -> Result<Vec<Action>, YfError> {
        Ok(self.actions_with_diagnostics(range).await?.into_data())
    }

    /// Corporate actions with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::actions`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn actions_with_diagnostics(
        &self,
        range: Option<Range>,
    ) -> Result<YfResponse<Vec<Action>>, YfError> {
        with_call_options(self.options.clone(), || async {
            let instrument = resolve(&self.client, &self.symbol).await?;
            let window = HistoryBuilder::new(&self.client, self.symbol.clone())
                .with_options(self.options.clone())
                .range(range.unwrap_or(Range::Max))
                .window(chrono::Utc::now())?;
            let corporate = corporate_events(&self.client, &instrument).await?;
            let actions = actions_by_ex_date(&corporate, self.display())?;
            let filtered = actions
                .into_iter()
                .filter(|a| match a {
                    Action::Dividend { date, .. }
                    | Action::Split { date, .. }
                    | Action::CapitalGain { date, .. } => window.start.is_none_or(|s| *date >= s),
                    _ => true,
                })
                .collect();
            Ok(YfResponse::new(filtered, crate::core::YfDiagnostics::new()))
        })
        .await
    }

    /// Cash dividends only (filter over [`Self::actions`]).
    ///
    /// Each entry is `(ex_date, amount)` in the display currency.
    ///
    /// # Errors
    /// Same as [`Self::actions`].
    pub async fn dividends(
        &self,
        range: Option<Range>,
    ) -> Result<Vec<(chrono::NaiveDate, Decimal)>, YfError> {
        Ok(self
            .actions(range)
            .await?
            .into_iter()
            .filter_map(|action| match action {
                Action::Dividend { date, amount } => Some((date, amount.amount())),
                _ => None,
            })
            .collect())
    }

    /// Stock splits only (filter over [`Self::actions`]).
    ///
    /// Each entry is `(ex_date, new_per_old)` where the ratio is `numerator / denominator`.
    ///
    /// # Errors
    /// Same as [`Self::actions`].
    pub async fn splits(
        &self,
        range: Option<Range>,
    ) -> Result<Vec<(chrono::NaiveDate, Decimal)>, YfError> {
        Ok(self
            .actions(range)
            .await?
            .into_iter()
            .filter_map(|action| match action {
                Action::Split {
                    date,
                    numerator,
                    denominator,
                } => {
                    let ratio = Decimal::from(numerator.get()) / Decimal::from(denominator.get());
                    Some((date, ratio))
                }
                _ => None,
            })
            .collect())
    }

    /// Order book (`BestLimits`).
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for indices and non-TSETMC instruments.
    pub async fn orderbook(&self) -> Result<OrderBook, YfError> {
        let instrument = self.instrument().await?;
        market::orderbook(&self.client, &instrument, self.display()).await
    }

    /// Latest session's individual vs. institutional breakdown.
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for indices and non-TSETMC instruments.
    pub async fn client_types(&self) -> Result<ClientTypes, YfError> {
        let instrument = self.instrument().await?;
        market::client_types(&self.client, &instrument).await
    }

    /// Daily individual vs. institutional history (legacy `old.tsetmc.com` feed).
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for indices and non-TSETMC instruments.
    pub async fn client_type_history(&self) -> Result<Vec<ClientTypeDay>, YfError> {
        let instrument = self.instrument().await?;
        market::client_type_history(&self.client, &instrument, self.display()).await
    }

    /// Major shareholders on the last session, largest first.
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for indices and non-TSETMC instruments.
    pub async fn major_holders(&self) -> Result<Vec<MajorHolder>, YfError> {
        let instrument = self.instrument().await?;
        market::major_holders(&self.client, &instrument).await
    }

    /// Expiration dates (Unix timestamps, UTC midnight) of options written on this
    /// instrument, nearest first.
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for indices and non-TSETMC instruments.
    pub async fn options(&self) -> Result<Vec<i64>, YfError> {
        let instrument = self.instrument().await?;
        Ok(market::expirations(&self.client, &instrument)
            .await?
            .into_iter()
            .map(market::expiration_timestamp)
            .collect())
    }

    /// Calls and puts for an expiration timestamp (nearest expiration when `None`).
    ///
    /// # Errors
    /// Returns [`YfError::NotFound`] when no options are listed, or
    /// [`YfError::InvalidParams`] for an unknown expiration.
    pub async fn option_chain(&self, date: Option<i64>) -> Result<OptionChain, YfError> {
        let expiry = date.map(market::timestamp_date).transpose()?;
        let instrument = self.instrument().await?;
        market::option_chain(&self.client, &instrument, expiry, self.display()).await
    }

    /// Calls and puts for an expiration given as a Gregorian (`2026-10-21`), Jalali
    /// (`1405/07/29`) or `dEven` (`20261021`) date string.
    ///
    /// # Errors
    /// Same as [`Ticker::option_chain`], plus [`YfError::InvalidParams`] for bad dates.
    pub async fn option_chain_on(&self, date: &str) -> Result<OptionChain, YfError> {
        let expiry = parse_date(date)?;
        let instrument = self.instrument().await?;
        market::option_chain(&self.client, &instrument, Some(expiry), self.display()).await
    }

    async fn statement(
        &self,
        statement: Statement,
        quarterly: bool,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        let display =
            resolve_display_currency(override_currency.as_ref(), self.client.display_currency())?;
        let instrument = self.require_company().await?;
        fundamentals::statements(
            &self.client,
            &instrument.symbol,
            statement,
            quarterly,
            display,
        )
        .await
    }

    async fn require_company(&self) -> Result<ResolvedInstrument, YfError> {
        let instrument = self.instrument().await?;
        if instrument.is_tsetmc()
            && matches!(
                instrument.kind,
                InstrumentKind::Equity | InstrumentKind::Etf
            )
        {
            Ok(instrument)
        } else {
            Err(YfError::Unsupported(format!(
                "financial statements are not available for {:?}",
                instrument.kind
            )))
        }
    }

    /// Annual income statement from Codal (falls back to interim filings when no annual
    /// filing exists).
    ///
    /// # Errors
    /// Returns [`YfError::Unsupported`] for non-company instruments,
    /// [`YfError::NotFound`] when Codal has no filings, or transport errors.
    pub async fn income_stmt(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Income, false, override_currency)
            .await
    }

    /// Income statement from every interim and annual filing.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn quarterly_income_stmt(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Income, true, override_currency)
            .await
    }

    /// Annual balance sheet from Codal.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn balance_sheet(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Balance, false, override_currency)
            .await
    }

    /// Balance sheet from every interim and annual filing.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn quarterly_balance_sheet(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Balance, true, override_currency)
            .await
    }

    /// Annual cash-flow statement from Codal.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn cashflow(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Cashflow, false, override_currency)
            .await
    }

    /// Cash-flow statement from every interim and annual filing.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn quarterly_cashflow(
        &self,
        override_currency: Option<Currency>,
    ) -> Result<StatementTable, YfError> {
        self.statement(Statement::Cashflow, true, override_currency)
            .await
    }

    /// Monthly activity reports from Codal (last ~2 Jalali years).
    ///
    /// Values are left unscaled and the table carries no currency because these
    /// reports mix physical quantities with amounts.
    ///
    /// # Errors
    /// Same as [`Ticker::income_stmt`].
    pub async fn monthly_activity(&self) -> Result<StatementTable, YfError> {
        let instrument = self.require_company().await?;
        fundamentals::monthly_activity(&self.client, &instrument.symbol).await
    }

    /// Returns a [`NewsBuilder`] for Codal filings and TSETMC supervisor messages.
    #[must_use]
    pub fn news_builder(&self) -> NewsBuilder {
        NewsBuilder::new(&self.client, self.symbol.clone()).with_options(self.options.clone())
    }

    /// Fetches the latest news articles for the ticker.
    ///
    /// Combines Codal prepared filings and TSETMC supervisor messages (same
    /// behavior as `yfinance-ir` `Ticker.news`). Each article’s
    /// [`NewsArticle::published_at`] comes from Codal
    /// `publishDateTime_Gregorian` (else `publishDateTime_DEven`) or supervisor
    /// `dEven`+`hEven`; see [`crate::news`] module docs.
    ///
    /// # Errors
    ///
    /// Returns [`YfError::Unsupported`] for non-TSETMC instruments, or resolve /
    /// transport / mapping failures from [`NewsBuilder`].
    pub async fn news(&self) -> Result<Vec<NewsArticle>, YfError> {
        self.news_builder().fetch().await
    }
}
