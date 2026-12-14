//! Symbol normalization and provider routing.

use unicode_normalization::UnicodeNormalization;

use crate::core::{YfClient, YfError};
use crate::providers::{sci, tsetmc};

/// Upstream data provider selected by resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataSource {
    /// Tehran Securities Exchange Technology Management Co.
    Tsetmc,
    /// TGJU FX / gold / coin.
    Tgju,
    /// Statistical Centre of Iran CPI workbooks.
    Sci,
    /// Crypto exchanges (Nobitex / Wallex).
    Crypto,
}

/// Instrument kind classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstrumentKind {
    /// Ordinary equity.
    Equity,
    /// Exchange-traded fund / صندوق.
    Etf,
    /// Market index.
    Index,
    /// Bond / مرابحه.
    Bond,
    /// Option contract.
    Option,
    /// FX rate series.
    Currency,
    /// Commodity (gold / coin).
    Commodity,
    /// Crypto pair.
    Crypto,
    /// Macro series (CPI).
    Macro,
}

/// Resolved market instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInstrument {
    /// Provider instrument code (`InsCode`, TGJU slug, pair, or CPI alias).
    pub ins_code: String,
    /// Display / trading symbol.
    pub symbol: String,
    /// Long name when known.
    pub name: String,
    /// ISIN when known.
    pub isin: Option<String>,
    /// TSETMC flow (1 بورس, 2 فرابورس).
    pub flow: i32,
    /// Instrument classification.
    pub kind: InstrumentKind,
    /// Provider that owns this instrument.
    pub source: DataSource,
    /// Alternate instrument codes (`InsCode`s) for the same symbol.
    pub alt_ins_codes: Vec<String>,
    /// Market title / board label.
    pub market: String,
}

impl ResolvedInstrument {
    /// Whether this instrument is served by TSETMC.
    #[must_use]
    pub const fn is_tsetmc(&self) -> bool {
        matches!(self.source, DataSource::Tsetmc)
    }
}

/// NFKC + Arabic/Persian letter unification + whitespace squeeze.
///
/// ZWNJ is removed by default so labels match regardless of typing style.
#[must_use]
pub fn normalize(text: &str) -> String {
    normalize_with(text, true)
}

/// Like [`normalize`], with optional ZWNJ stripping.
#[must_use]
pub fn normalize_with(text: &str, strip_zwnj: bool) -> String {
    let mut out: String = text.nfkc().collect();
    out = out
        .chars()
        .map(|ch| match ch {
            'ي' => 'ی',
            'ك' => 'ک',
            'ة' => 'ه',
            '\u{200f}' | '\u{200e}' => '\0',
            '\u{200c}' if strip_zwnj => '\0',
            other => other,
        })
        .filter(|ch| *ch != '\0')
        .collect();
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_ins_code(raw: &str) -> bool {
    let len = raw.len();
    (10..=20).contains(&len) && raw.bytes().all(|b| b.is_ascii_digit())
}

fn is_isin(raw: &str) -> bool {
    let upper = raw.to_ascii_uppercase();
    upper.len() == 12
        && upper.starts_with("IR")
        && upper.bytes().skip(2).all(|b| b.is_ascii_alphanumeric())
}

fn is_crypto_pair(raw: &str) -> bool {
    let upper = raw.to_ascii_uppercase();
    let Some((base, quote)) = upper.split_once('-') else {
        return false;
    };
    let base_ok = (2..=10).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_alphanumeric());
    base_ok && matches!(quote, "IRT" | "USDT" | "RLS")
}

fn is_tgju_query(raw: &str) -> bool {
    let upper = raw.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "USD"
            | "EUR"
            | "AED"
            | "GBP"
            | "TRY"
            | "CNY"
            | "CAD"
            | "AUD"
            | "GOLD18"
            | "GOLD24"
            | "MESGHAL"
            | "ONS"
            | "COIN"
            | "COIN_HALF"
            | "COIN_QUARTER"
            | "COIN_GRAM"
    ) {
        return true;
    }
    !raw.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn kind_from(isin: Option<&str>, market_title: &str, group_code: &str) -> InstrumentKind {
    if market_title.contains("صندوق") {
        return InstrumentKind::Etf;
    }
    let code = isin
        .unwrap_or("")
        .get(..4)
        .unwrap_or("")
        .to_ascii_uppercase();
    if code == "IRT1" || code == "IRT3" {
        return InstrumentKind::Etf;
    }
    if code.starts_with("IRB") {
        return InstrumentKind::Bond;
    }
    if code == "IRO9" || code.starts_with("IRS") {
        return InstrumentKind::Option;
    }
    if group_code.starts_with('6') {
        return InstrumentKind::Option;
    }
    InstrumentKind::Equity
}

async fn instrument_from_ins(
    client: &YfClient,
    ins_code: &str,
    alts: Vec<String>,
) -> Result<ResolvedInstrument, YfError> {
    let identity = tsetmc::identity(client, ins_code).await?;
    let isin = identity.c_isin.filter(|s| !s.is_empty());
    let market = normalize(identity.cgr_val_cot_title.as_deref().unwrap_or(""));
    let group = identity.cgr_val_cot.unwrap_or_default();
    let kind = kind_from(isin.as_deref(), &market, &group);
    let symbol = normalize(
        identity
            .l_val18_afc
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(ins_code),
    );
    let name = normalize(identity.l_val30.as_deref().unwrap_or(""));
    Ok(ResolvedInstrument {
        ins_code: ins_code.to_owned(),
        symbol,
        name,
        isin,
        flow: identity.flow.unwrap_or(0),
        kind,
        source: DataSource::Tsetmc,
        alt_ins_codes: alts,
        market,
    })
}

async fn last_trade_deven(client: &YfClient, ins_code: &str) -> i64 {
    tsetmc::closing_price_info(client, ins_code)
        .await
        .map_or(0, |info| info.d_even.unwrap_or(0))
}

async fn match_symbol(client: &YfClient, key: &str) -> Result<Option<ResolvedInstrument>, YfError> {
    let rows = tsetmc::search(client, key).await?;
    let mut exact: Vec<_> = rows
        .into_iter()
        .filter(|r| normalize(r.l_val18_afc.as_deref().unwrap_or("")) == key)
        .collect();
    if exact.is_empty() {
        return Ok(None);
    }
    if exact.len() == 1 {
        let primary = exact.remove(0);
        return Ok(Some(
            instrument_from_ins(client, &primary.ins_code, Vec::new()).await?,
        ));
    }

    let mut ranked = Vec::with_capacity(exact.len());
    for row in exact {
        let deven = last_trade_deven(client, &row.ins_code).await;
        ranked.push((deven, row));
    }
    ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
    let primary = ranked.remove(0).1;
    let alts = ranked.into_iter().map(|(_, r)| r.ins_code).collect();
    Ok(Some(
        instrument_from_ins(client, &primary.ins_code, alts).await?,
    ))
}

fn sci_instrument(alias: &str) -> Option<ResolvedInstrument> {
    let alias = alias.trim().to_ascii_uppercase();
    let prefix = sci::dataset_prefix(&alias)?;
    Some(ResolvedInstrument {
        ins_code: alias.clone(),
        symbol: alias,
        name: prefix.to_owned(),
        isin: None,
        flow: 0,
        kind: InstrumentKind::Macro,
        source: DataSource::Sci,
        alt_ins_codes: Vec::new(),
        market: String::new(),
    })
}

fn ins_code_string(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Match a TSETMC index by its `lVal30` name (`GetIndexB1LastAll`, flows 1 then 2).
async fn match_index(client: &YfClient, key: &str) -> Result<Option<ResolvedInstrument>, YfError> {
    for flow in [1_u8, 2] {
        let rows = match tsetmc::indices_all(client, flow).await {
            Ok(rows) => rows,
            Err(
                YfError::MissingData(_)
                | YfError::NotFound(_)
                | YfError::ServerError { .. }
                | YfError::Status { .. },
            ) => continue,
            Err(err) => return Err(err),
        };
        for row in rows {
            let name = normalize(row.l_val30.as_deref().unwrap_or(""));
            if name != key {
                continue;
            }
            let Some(ins_code) = ins_code_string(row.ins_code.as_ref()) else {
                continue;
            };
            return Ok(Some(ResolvedInstrument {
                ins_code,
                symbol: key.to_owned(),
                name,
                isin: None,
                flow: i32::from(flow),
                kind: InstrumentKind::Index,
                source: DataSource::Tsetmc,
                alt_ins_codes: Vec::new(),
                market: String::new(),
            }));
        }
    }
    Ok(None)
}

/// Resolve a user query to a [`ResolvedInstrument`].
///
/// Resolution order matches the Python package (its sqlite cache is not ported):
/// crypto → SCI → TGJU → `InsCode` → ISIN → TSETMC symbol → TSETMC index name.
///
/// Crypto pairs and TGJU aliases are recognized so callers get a typed
/// [`YfError::Unsupported`] instead of a misleading TSETMC miss.
///
/// # Errors
/// Returns [`YfError::NotFound`] when no provider recognizes the query,
/// [`YfError::Unsupported`] for providers this crate does not implement, or
/// transport/data errors from upstream.
pub async fn resolve(client: &YfClient, query: &str) -> Result<ResolvedInstrument, YfError> {
    let raw = query.trim();
    if raw.is_empty() {
        return Err(YfError::NotFound(query.to_owned()));
    }
    let key = normalize(raw);

    if is_crypto_pair(raw) {
        return Err(YfError::Unsupported(format!(
            "{raw}: crypto pairs (Nobitex / Wallex) are not supported by this crate; \
             it covers TSETMC, Codal and SCI only"
        )));
    }

    if let Some(instrument) = sci_instrument(raw) {
        return Ok(instrument);
    }

    if !is_ins_code(raw) && is_tgju_query(raw) {
        return Err(YfError::Unsupported(format!(
            "{raw}: TGJU FX / gold / coin series are not supported by this crate; \
             it covers TSETMC, Codal and SCI only"
        )));
    }

    if is_ins_code(raw) {
        return instrument_from_ins(client, raw, Vec::new()).await;
    }

    if is_isin(raw) {
        return Err(YfError::NotFound(format!(
            "{raw} (TSETMC search does not accept ISINs; resolve the Persian symbol \
             or the numeric InsCode instead)"
        )));
    }

    if let Some(instrument) = match_symbol(client, &key).await? {
        return Ok(instrument);
    }

    if let Some(instrument) = match_index(client, &key).await? {
        return Ok(instrument);
    }

    Err(YfError::NotFound(raw.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_unifies_arabic_letters() {
        assert_eq!(normalize("فولاد‌مباركه"), "فولادمبارکه");
    }

    #[test]
    fn detects_ins_code_and_crypto() {
        assert!(is_ins_code("46348559193224090"));
        assert!(is_crypto_pair("BTC-IRT"));
        assert!(is_isin("IRO1FOLD0009"));
    }

    #[test]
    fn sci_aliases_resolve_offline() {
        let cpi = sci_instrument("cpi_urban").unwrap();
        assert_eq!(cpi.symbol, "CPI_URBAN");
        assert_eq!(cpi.name, "ts_urban");
        assert_eq!(cpi.kind, InstrumentKind::Macro);
        assert_eq!(cpi.source, DataSource::Sci);
        assert!(sci_instrument("PPI").is_none());
    }
}
