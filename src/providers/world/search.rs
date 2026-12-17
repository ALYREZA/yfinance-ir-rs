//! Symbol search for the venues that publish a search or a tradable-list endpoint.

use reqwest::header::HeaderMap;
use serde_json::Value;

use super::bars::seg;
use super::http::get_value;
use crate::core::{YfClient, YfError};
use crate::resolve::DataSource;
use crate::search::{SearchResponse, SearchResult};

pub(super) async fn fetch(
    client: &YfClient,
    source: DataSource,
    query: &str,
    limit: usize,
) -> Result<SearchResponse, YfError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(YfError::InvalidParams("search query is empty".into()));
    }
    let hits = match source {
        DataSource::Binance => binance(client, query, limit).await?,
        DataSource::Bybit => {
            list_symbols(
                client,
                "https://api.bybit.com/v5/market/instruments-info?category=spot&limit=1000",
                "/result/list",
                "symbol",
                DataSource::Bybit,
                query,
                limit,
            )
            .await?
        }
        DataSource::Okx => {
            list_symbols(
                client,
                "https://www.okx.com/api/v5/public/instruments?instType=SPOT",
                "/data",
                "instId",
                DataSource::Okx,
                query,
                limit,
            )
            .await?
        }
        DataSource::Yahoo => yahoo(client, query, limit).await?,
        DataSource::CoinGecko => coingecko(client, query, limit).await?,
        DataSource::DexScreener => dex(client, query, limit).await?,
        DataSource::Moex => moex(client, query, limit).await?,
        DataSource::Polymarket => polymarket(client, query, limit).await?,
        _ => {
            return Err(YfError::Unsupported(format!(
                "search {} by passing {} :SYMBOL to Ticker; this venue has no text search here",
                source.label(),
                source.label()
            )));
        }
    };
    Ok(SearchResponse { results: hits })
}

fn hit(source: DataSource, api: &str, name: impl Into<String>) -> SearchResult {
    SearchResult {
        symbol: format!("{}:{api}", source.label()),
        name: name.into(),
        ins_code: api.to_owned(),
        isin: None,
        exchange: Some(source.label().into()),
        market: None,
        source,
    }
}

fn contains(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_uppercase()
        .contains(&needle.to_ascii_uppercase())
}

async fn binance(
    client: &YfClient,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>, YfError> {
    let value = get_value(
        client,
        "https://api.binance.com/api/v3/exchangeInfo?symbolStatus=TRADING&showPermissionSets=false",
        HeaderMap::new(),
    )
    .await?;
    let symbols = value
        .pointer("/symbols")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Binance exchangeInfo had no symbols".into()))?;
    Ok(symbols
        .iter()
        .filter_map(|row| {
            let symbol = row.get("symbol")?.as_str()?;
            let base = row.get("baseAsset").and_then(Value::as_str).unwrap_or("");
            let quote = row.get("quoteAsset").and_then(Value::as_str).unwrap_or("");
            if contains(symbol, query) || contains(base, query) {
                Some(hit(DataSource::Binance, symbol, format!("{base}/{quote}")))
            } else {
                None
            }
        })
        .take(limit)
        .collect())
}

async fn list_symbols(
    client: &YfClient,
    url: &str,
    pointer: &str,
    field: &str,
    source: DataSource,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>, YfError> {
    let value = get_value(client, url, HeaderMap::new()).await?;
    let rows = value
        .pointer(pointer)
        .and_then(Value::as_array)
        .ok_or_else(|| {
            YfError::InvalidData(format!("{} listing had no {pointer}", source.label()))
        })?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let symbol = row.get(field)?.as_str()?;
            contains(symbol, query).then(|| hit(source, symbol, symbol.to_owned()))
        })
        .take(limit)
        .collect())
}

async fn yahoo(client: &YfClient, query: &str, limit: usize) -> Result<Vec<SearchResult>, YfError> {
    let url = format!(
        "https://query1.finance.yahoo.com/v1/finance/search?q={}",
        seg(query)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let quotes = value
        .pointer("/quotes")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("Yahoo search had no quotes".into()))?;
    Ok(quotes
        .iter()
        .filter_map(|row| {
            let symbol = row.get("symbol")?.as_str()?;
            let name = row
                .get("shortname")
                .or_else(|| row.get("longname"))
                .and_then(Value::as_str)
                .unwrap_or(symbol);
            Some(hit(DataSource::Yahoo, symbol, name.to_owned()))
        })
        .take(limit)
        .collect())
}

async fn coingecko(
    client: &YfClient,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>, YfError> {
    let url = format!(
        "https://api.coingecko.com/api/v3/search?query={}",
        seg(query)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let coins = value
        .pointer("/coins")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("CoinGecko search had no coins".into()))?;
    Ok(coins
        .iter()
        .filter_map(|row| {
            let id = row.get("id")?.as_str()?;
            let name = row.get("name").and_then(Value::as_str).unwrap_or(id);
            Some(hit(DataSource::CoinGecko, id, name.to_owned()))
        })
        .take(limit)
        .collect())
}

async fn dex(client: &YfClient, query: &str, limit: usize) -> Result<Vec<SearchResult>, YfError> {
    let url = format!(
        "https://api.dexscreener.com/latest/dex/search?q={}",
        seg(query)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let empty = Vec::new();
    let pairs = value
        .pointer("/pairs")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .filter_map(|row| {
            let chain = row.get("chainId")?.as_str()?;
            let address = row.get("pairAddress")?.as_str()?;
            let base = row
                .pointer("/baseToken/symbol")
                .and_then(Value::as_str)
                .unwrap_or("");
            let quote = row
                .pointer("/quoteToken/symbol")
                .and_then(Value::as_str)
                .unwrap_or("");
            let api = format!("{chain}/{address}");
            Some(hit(
                DataSource::DexScreener,
                &api,
                format!("{base}/{quote}"),
            ))
        })
        .take(limit)
        .collect();
    Ok(pairs)
}

async fn moex(client: &YfClient, query: &str, limit: usize) -> Result<Vec<SearchResult>, YfError> {
    let url = format!(
        "https://iss.moex.com/iss/securities.json?iss.meta=off&q={}&limit={limit}",
        seg(query)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let columns = value
        .pointer("/securities/columns")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("MOEX search had no columns".into()))?;
    let data = value
        .pointer("/securities/data")
        .and_then(Value::as_array)
        .ok_or_else(|| YfError::InvalidData("MOEX search had no data".into()))?;
    let pos = |name: &str| {
        columns
            .iter()
            .position(|column| column.as_str() == Some(name))
    };
    let (Some(secid), Some(name)) = (pos("secid"), pos("shortname").or_else(|| pos("name"))) else {
        return Err(YfError::InvalidData(
            "MOEX search columns were incomplete".into(),
        ));
    };
    Ok(data
        .iter()
        .filter_map(|row| {
            let row = row.as_array()?;
            let symbol = row.get(secid)?.as_str()?;
            let label = row.get(name).and_then(Value::as_str).unwrap_or(symbol);
            Some(hit(DataSource::Moex, symbol, label.to_owned()))
        })
        .take(limit)
        .collect())
}

async fn polymarket(
    client: &YfClient,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>, YfError> {
    let url = format!(
        "https://gamma-api.polymarket.com/public-search?q={}",
        seg(query)
    );
    let value = get_value(client, &url, HeaderMap::new()).await?;
    let empty = Vec::new();
    let events = value
        .get("events")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let mut hits = Vec::new();
    for event in events {
        let markets = event.get("markets").and_then(Value::as_array);
        let Some(markets) = markets else { continue };
        for market in markets {
            if hits.len() >= limit {
                break;
            }
            let question = market
                .get("question")
                .and_then(Value::as_str)
                .unwrap_or("market");
            let token = market
                .pointer("/clobTokenIds")
                .and_then(Value::as_str)
                .or_else(|| market.pointer("/clobTokenIds/0").and_then(Value::as_str));
            let Some(token) = token else { continue };
            let token = token.trim_matches(|ch| ch == '[' || ch == ']' || ch == '"');
            if token.is_empty() {
                continue;
            }
            hits.push(hit(DataSource::Polymarket, token, question.to_owned()));
        }
    }
    Ok(hits)
}
