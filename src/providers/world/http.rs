//! JSON GET/POST for world venues, with optional API-key headers.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;

use crate::core::{YfClient, YfError, get_json_headers, post_json};

pub(super) fn header(
    name: &'static str,
    value: &str,
) -> Result<(HeaderName, HeaderValue), YfError> {
    let value = HeaderValue::from_str(value).map_err(|_| {
        YfError::InvalidParams(format!(
            "{name} contains a character that cannot be a header"
        ))
    })?;
    Ok((HeaderName::from_static(name), value))
}

pub(super) async fn get_value(
    client: &YfClient,
    url: &str,
    headers: HeaderMap,
) -> Result<Value, YfError> {
    let url = client.map_world_url(url)?;
    get_json_headers(client, &url, headers).await
}

pub(super) async fn post_value(
    client: &YfClient,
    url: &str,
    body: &Value,
    headers: HeaderMap,
) -> Result<Value, YfError> {
    let url = client.map_world_url(url)?;
    post_json(client, &url, body, headers).await
}

pub(super) fn missing_key(what: &str) -> YfError {
    YfError::InvalidParams(format!(
        "{what} is not set on YfClient; add it with the client builder"
    ))
}
