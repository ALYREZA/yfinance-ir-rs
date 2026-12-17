//! `VENUE:SYMBOL` parsing for the international venues.

use crate::core::YfError;
use crate::resolve::{DataSource, InstrumentKind, ResolvedInstrument};

/// A parsed world symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub source: DataSource,
    /// Symbol the venue's API expects.
    pub api: String,
    /// `VENUE:SYMBOL` callers pass back to [`crate::Ticker`].
    pub display: String,
    pub kind: InstrumentKind,
    /// ISO (or `paft`) currency code of prices. `XXX` for dimensionless series.
    pub currency: &'static str,
    pub perpetual: bool,
}

/// Parse `VENUE:SYMBOL`. `Ok(None)` when `raw` has no known venue prefix.
pub fn parse(raw: &str) -> Result<Option<Parsed>, YfError> {
    let raw = raw.trim();
    let Some((prefix, rest)) = raw.split_once(':') else {
        return Ok(None);
    };
    let Some(source) = prefix_source(prefix) else {
        return Ok(None);
    };
    let rest = rest.trim();
    if rest.is_empty() {
        return Err(YfError::InvalidParams(format!(
            "{raw} is missing the symbol after the venue"
        )));
    }
    Ok(Some(build(source, rest)?))
}

pub(super) fn instrument(parsed: &Parsed) -> ResolvedInstrument {
    ResolvedInstrument {
        ins_code: parsed.api.clone(),
        symbol: parsed.display.clone(),
        name: parsed.display.clone(),
        isin: None,
        flow: 0,
        kind: parsed.kind,
        source: parsed.source,
        alt_ins_codes: Vec::new(),
        market: if parsed.perpetual {
            "perpetual".into()
        } else {
            String::new()
        },
    }
}

fn prefix_source(prefix: &str) -> Option<DataSource> {
    Some(match prefix.trim().to_ascii_uppercase().as_str() {
        "BINANCE" => DataSource::Binance,
        "COINBASE" => DataSource::Coinbase,
        "OKX" => DataSource::Okx,
        "KRAKEN" => DataSource::Kraken,
        "BYBIT" => DataSource::Bybit,
        "BITGET" => DataSource::Bitget,
        "KUCOIN" => DataSource::KuCoin,
        "GATE" | "GATEIO" => DataSource::Gate,
        "MEXC" => DataSource::Mexc,
        "BITVAVO" => DataSource::Bitvavo,
        "BITSTAMP" => DataSource::Bitstamp,
        "HYPERLIQUID" => DataSource::Hyperliquid,
        "COINGECKO" => DataSource::CoinGecko,
        "DEX" | "DEXSCREENER" => DataSource::DexScreener,
        "CRYPTOCAP" => DataSource::CryptoCap,
        "YAHOO" => DataSource::Yahoo,
        "ALPACA" => DataSource::Alpaca,
        "MOEX" => DataSource::Moex,
        "OANDA" => DataSource::Oanda,
        "BIQUOTE" => DataSource::Biquote,
        "POLYMARKET" => DataSource::Polymarket,
        "KALSHI" => DataSource::Kalshi,
        "CMC" => DataSource::CoinMarketCap,
        _ => return None,
    })
}

fn build(source: DataSource, rest: &str) -> Result<Parsed, YfError> {
    let (api, perpetual) = api_symbol(source, rest)?;
    let currency = currency_of(source, &api);
    let kind = kind_of(source, &api);
    let shown = if perpetual {
        format!("{}:{api}.P", source.label())
    } else {
        format!("{}:{api}", source.label())
    };
    Ok(Parsed {
        source,
        api,
        display: shown,
        kind,
        currency,
        perpetual,
    })
}

#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "perpetual suffix on an already uppercased symbol, not a file path"
)]
fn api_symbol(source: DataSource, rest: &str) -> Result<(String, bool), YfError> {
    let upper = rest.to_ascii_uppercase();
    let perpetual = matches!(
        source,
        DataSource::Binance | DataSource::Bybit | DataSource::Bitget
    ) && upper.ends_with(".P");
    let bare = if perpetual {
        upper.trim_end_matches(".P").to_owned()
    } else {
        match source {
            DataSource::Bitstamp | DataSource::CoinGecko => rest.to_ascii_lowercase(),
            DataSource::DexScreener => {
                let (network, pool) = rest.split_once('/').ok_or_else(|| {
                    YfError::InvalidParams(
                        "DEXSCREENER symbols are network/pool, for example ethereum/0xabc".into(),
                    )
                })?;
                if network.is_empty() || pool.is_empty() {
                    return Err(YfError::InvalidParams(
                        "DEXSCREENER symbols need both a network and a pool address".into(),
                    ));
                }
                format!("{}/{}", network.to_ascii_lowercase(), pool)
            }
            DataSource::CryptoCap => {
                const ALLOWED: &[&str] = &["TOTAL", "TOTAL2", "TOTAL3", "BTC.D", "ETH.D", "USDT.D"];
                if !ALLOWED.contains(&upper.as_str()) {
                    return Err(YfError::InvalidParams(format!(
                        "{upper} is not a crypto-cap index; use {}",
                        ALLOWED.join(", ")
                    )));
                }
                upper
            }
            DataSource::CoinMarketCap => match upper.as_str() {
                "FEAR_GREED" | "FEAR-GREED" | "FEAR" => "FEAR_GREED".into(),
                "ALTCOIN_SEASON" | "ALTCOIN-SEASON" | "ALTSEASON" => "ALTCOIN_SEASON".into(),
                _ => {
                    return Err(YfError::InvalidParams(
                        "CMC symbols are FEAR_GREED and ALTCOIN_SEASON".into(),
                    ));
                }
            },
            DataSource::Kalshi => {
                if !rest.contains('/') {
                    return Err(YfError::InvalidParams(
                        "KALSHI symbols are SERIES/TICKER".into(),
                    ));
                }
                upper
            }
            _ => upper,
        }
    };
    if bare.is_empty() {
        return Err(YfError::InvalidParams("symbol is empty".into()));
    }
    Ok((bare, perpetual))
}

fn kind_of(source: DataSource, api: &str) -> InstrumentKind {
    match source {
        DataSource::Yahoo | DataSource::Alpaca | DataSource::Moex => {
            if api.starts_with('^') {
                InstrumentKind::Index
            } else {
                InstrumentKind::Equity
            }
        }
        DataSource::Oanda => InstrumentKind::Currency,
        DataSource::Biquote => {
            if api.starts_with("XAU") || api.starts_with("XAG") || api.contains("OIL") {
                InstrumentKind::Commodity
            } else if api.ends_with("USD") || api.ends_with("EUR") || api.ends_with("TRY") {
                InstrumentKind::Currency
            } else {
                InstrumentKind::Equity
            }
        }
        DataSource::Polymarket | DataSource::Kalshi => InstrumentKind::Prediction,
        DataSource::CryptoCap | DataSource::CoinMarketCap => InstrumentKind::Index,
        _ => InstrumentKind::Crypto,
    }
}

#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "dominance symbols end in .D; this is not a file path"
)]
pub(super) fn currency_of(source: DataSource, api: &str) -> &'static str {
    match source {
        DataSource::Polymarket | DataSource::Kalshi | DataSource::CoinMarketCap => "XXX",
        DataSource::CryptoCap => {
            if api.ends_with(".D") {
                "XXX"
            } else {
                "USD"
            }
        }
        DataSource::Moex => "RUB",
        DataSource::Oanda => oanda_quote(api),
        DataSource::Yahoo
        | DataSource::Alpaca
        | DataSource::CoinGecko
        | DataSource::DexScreener
        | DataSource::Hyperliquid
        | DataSource::Biquote => "USD",
        DataSource::Bitvavo => quote_ccy(api, "EUR"),
        _ => quote_ccy(api, "USDT"),
    }
}

fn quote_ccy(api: &str, default: &'static str) -> &'static str {
    let upper = api.to_ascii_uppercase();
    for (suffix, code) in [
        ("USDT", "USDT"),
        ("USDC", "USDC"),
        ("USD", "USD"),
        ("EUR", "EUR"),
        ("GBP", "GBP"),
        ("JPY", "JPY"),
        ("TRY", "TRY"),
        ("BTC", "BTC"),
        ("ETH", "ETH"),
    ] {
        if upper.ends_with(suffix) {
            return code;
        }
    }
    default
}

fn oanda_quote(api: &str) -> &'static str {
    match api.rsplit_once('_').map(|(_, quote)| quote) {
        Some("EUR") => "EUR",
        Some("GBP") => "GBP",
        Some("JPY") => "JPY",
        Some("CHF") => "CHF",
        Some("AUD") => "AUD",
        Some("CAD") => "CAD",
        Some("NZD") => "NZD",
        _ => "USD",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binance_perp_and_cap_symbols() {
        let perp = parse("binance:btcusdt.p").unwrap().unwrap();
        assert!(perp.perpetual);
        assert_eq!(perp.api, "BTCUSDT");
        assert_eq!(perp.display, "BINANCE:BTCUSDT.P");
        assert_eq!(perp.currency, "USDT");

        let cap = parse("CRYPTOCAP:btc.d").unwrap().unwrap();
        assert_eq!(cap.api, "BTC.D");
        assert_eq!(cap.currency, "XXX");
        assert_eq!(cap.kind, InstrumentKind::Index);

        assert!(parse("فولاد").unwrap().is_none());
        assert!(parse("CRYPTOCAP:NOPE").is_err());
    }
}
