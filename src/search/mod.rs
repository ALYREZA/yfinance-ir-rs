//! Symbol lookup over TSETMC's instrument search (`yfinance_ir.Search`).

use crate::core::{CallOptions, YfClient, YfError, YfResponse, with_call_options};
use crate::providers::tsetmc;
use crate::providers::world;
use crate::resolve::{DataSource, normalize};

const DEFAULT_MAX_RESULTS: usize = 10;

/// One search hit.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchResult {
    /// Normalized trading symbol (`lVal18AFC`).
    pub symbol: String,
    /// Normalized long name (`lVal30`).
    pub name: String,
    /// TSETMC `InsCode`.
    pub ins_code: String,
    /// ISIN (TSETMC search usually omits it).
    pub isin: Option<String>,
    /// Exchange title (`flowTitle`).
    pub exchange: Option<String>,
    /// Market board title (`cgrValCotTitle`).
    pub market: Option<String>,
    /// Provider that produced the hit. Pass [`Self::symbol`] to [`crate::Ticker::new`].
    pub source: crate::resolve::DataSource,
}

/// Search response.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct SearchResponse {
    /// Hits in provider order, de-duplicated by `InsCode`.
    pub results: Vec<SearchResult>,
}

/// Builder for a TSETMC symbol search.
///
/// TSETMC only accepts Persian text; Latin tickers and ISINs return nothing.
///
/// ```no_run
/// use yfinance_ir_rs::{SearchBuilder, YfClient};
///
/// # async fn run() -> Result<(), yfinance_ir_rs::YfError> {
/// let client = YfClient::default();
/// let hits = SearchBuilder::new(&client, "فولاد").max_results(5).fetch().await?;
/// for hit in hits.results {
///     println!("{} {} {}", hit.symbol, hit.name, hit.ins_code);
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct SearchBuilder {
    client: YfClient,
    query: String,
    max_results: usize,
    source: Option<DataSource>,
    options: CallOptions,
}

impl SearchBuilder {
    /// Create a search for `query` (default: at most 10 results).
    #[must_use]
    pub fn new(client: &YfClient, query: impl Into<String>) -> Self {
        Self {
            client: client.clone(),
            query: query.into(),
            max_results: DEFAULT_MAX_RESULTS,
            source: None,
            options: CallOptions::default(),
        }
    }

    crate::core::impl_call_option_setters!();

    /// Maximum number of results.
    #[must_use]
    pub const fn max_results(mut self, n: usize) -> Self {
        self.max_results = n;
        self
    }

    /// Search one venue. A `VENUE:` prefix on the query wins over this.
    #[must_use]
    pub const fn source(mut self, source: DataSource) -> Self {
        self.source = Some(source);
        self
    }

    /// Run the search.
    ///
    /// # Errors
    /// Returns [`YfError::InvalidParams`] for an empty query, or transport failures.
    pub async fn fetch(&self) -> Result<SearchResponse, YfError> {
        Ok(self.fetch_with_diagnostics().await?.into_data())
    }

    /// Run the search with projection diagnostics.
    ///
    /// # Errors
    /// Same as [`Self::fetch`], plus [`YfError::DataQuality`] in strict mode.
    pub async fn fetch_with_diagnostics(&self) -> Result<YfResponse<SearchResponse>, YfError> {
        with_call_options(self.options.clone(), || async {
            let query = self.query.trim();
            if query.is_empty() {
                return Err(YfError::InvalidParams("search query is empty".into()));
            }
            if let Some(response) =
                world_search(&self.client, query, self.source, self.max_results).await?
            {
                return Ok(YfResponse::new(response, crate::core::YfDiagnostics::new()));
            }
            let rows = tsetmc::search(&self.client, query).await?;
            let mut results: Vec<SearchResult> = Vec::new();
            for row in rows {
                if results.len() >= self.max_results {
                    break;
                }
                if results.iter().any(|r| r.ins_code == row.ins_code) {
                    continue;
                }
                let non_empty = |s: Option<String>| s.filter(|v| !v.trim().is_empty());
                results.push(SearchResult {
                    symbol: normalize(row.l_val18_afc.as_deref().unwrap_or("")),
                    name: normalize(row.l_val30.as_deref().unwrap_or("")),
                    ins_code: row.ins_code,
                    isin: non_empty(row.c_isin),
                    exchange: non_empty(row.flow_title),
                    market: non_empty(row.cgr_val_cot_title),
                    source: DataSource::Tsetmc,
                });
            }
            Ok(YfResponse::new(
                SearchResponse { results },
                crate::core::YfDiagnostics::new(),
            ))
        })
        .await
    }
}

/// Convenience wrapper: `SearchBuilder::new(client, query).fetch()`.
///
/// # Errors
/// Same as [`SearchBuilder::fetch`].
pub async fn search(client: &YfClient, query: &str) -> Result<SearchResponse, YfError> {
    SearchBuilder::new(client, query).fetch().await
}

async fn world_search(
    client: &YfClient,
    query: &str,
    selected: Option<DataSource>,
    limit: usize,
) -> Result<Option<SearchResponse>, YfError> {
    if let Some(parsed) = world::parse(query)? {
        let rest = query.split_once(':').map_or(query, |(_, rest)| rest.trim());
        return Ok(Some(
            world::search(client, parsed.source, rest, limit).await?,
        ));
    }
    if let Some(source) = selected.filter(|source| source.is_world()) {
        return Ok(Some(world::search(client, source, query, limit).await?));
    }
    Ok(None)
}
