//! Low-level HTTP helpers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::Response;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, CONNECTION, HeaderMap, HeaderName, HeaderValue};
use serde::de::DeserializeOwned;
use url::Url;

use crate::core::retry::RetryConfig;
use crate::core::{YfClient, YfError};

const BLOCK_MARKERS: &[&str] = &[
    "مسدود",
    "دسترسی شما",
    "request rejected",
    "access denied",
    "cloudflare",
    "General Error Detected",
];

static LAST_CALL: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn last_call_map() -> &'static Mutex<HashMap<String, Instant>> {
    LAST_CALL.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn throttle(host: &str, min_interval: Duration) {
    if min_interval.is_zero() {
        return;
    }
    let wait = {
        let mut map = last_call_map().lock().expect("throttle lock poisoned");
        let now = Instant::now();
        let wait = map
            .get(host)
            .and_then(|prev| {
                let elapsed = now.saturating_duration_since(*prev);
                min_interval.checked_sub(elapsed)
            })
            .unwrap_or(Duration::ZERO);
        map.insert(host.to_owned(), now + wait);
        wait
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

fn default_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("fa,en;q=0.8"));
    headers
}

fn tsetmc_headers() -> HeaderMap {
    let mut headers = default_headers();
    headers.insert(
        HeaderName::from_static("referer"),
        HeaderValue::from_static("https://www.tsetmc.com/"),
    );
    headers.insert(
        HeaderName::from_static("origin"),
        HeaderValue::from_static("https://www.tsetmc.com"),
    );
    headers
}

/// Only the head of a body can be a WAF page; large HTML pages (SCI, Codal) may mention
/// marker words further down.
const BLOCK_SCAN_CHARS: usize = 4000;

fn looks_blocked(body: &str) -> bool {
    let head = body
        .char_indices()
        .nth(BLOCK_SCAN_CHARS)
        .map_or(body, |(idx, _)| &body[..idx]);
    let lower = head.to_ascii_lowercase();
    BLOCK_MARKERS.iter().any(|marker| {
        if marker.is_ascii() {
            lower.contains(&marker.to_ascii_lowercase())
        } else {
            head.contains(marker)
        }
    })
}

fn map_status(status: u16, url: &Url) -> YfError {
    let url = url.as_str().to_owned();
    match status {
        404 => YfError::NotFound(url),
        429 => YfError::RateLimited { url },
        500..=599 => YfError::ServerError { status, url },
        _ => YfError::Status { status, url },
    }
}

async fn send_with_retry_http(
    client: &YfClient,
    http: &reqwest::Client,
    url: &Url,
    headers: HeaderMap,
) -> Result<Response, YfError> {
    let retry: &RetryConfig = client.retry();
    let host = url.host_str().unwrap_or_default();
    let mut attempt = 0u32;

    loop {
        throttle(host, client.min_interval()).await;

        let request = http.get(url.clone()).headers(headers.clone());
        let result = request.send().await;

        match result {
            Ok(response) => {
                let status = response.status().as_u16();
                if status == 200 {
                    return Ok(response);
                }
                let should_retry = retry.enabled
                    && attempt < retry.max_retries
                    && retry.retry_on_status.contains(&status);
                if should_retry {
                    let delay = retry.delay_for_attempt(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(map_status(status, url));
            }
            Err(err) => {
                let timed_out = err.is_timeout();
                let connect = err.is_connect();
                let should_retry = retry.enabled
                    && attempt < retry.max_retries
                    && ((timed_out && retry.retry_on_timeout)
                        || (connect && retry.retry_on_connect));
                if should_retry {
                    let delay = retry.delay_for_attempt(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(err.into());
            }
        }
    }
}

async fn send_with_retry(
    client: &YfClient,
    url: &Url,
    headers: HeaderMap,
) -> Result<Response, YfError> {
    send_with_body(client, url, headers, None).await
}

async fn send_with_body(
    client: &YfClient,
    url: &Url,
    headers: HeaderMap,
    body: Option<&serde_json::Value>,
) -> Result<Response, YfError> {
    let retry: &RetryConfig = client.retry();
    let host = url.host_str().unwrap_or_default();
    let mut attempt = 0u32;

    loop {
        throttle(host, client.min_interval()).await;
        let mut request = body.map_or_else(
            || client.http().get(url.clone()),
            |body| client.http().post(url.clone()).json(body),
        );
        request = request.headers(headers.clone());
        match request.send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                if status == 200 {
                    return Ok(response);
                }
                let should_retry = retry.enabled
                    && attempt < retry.max_retries
                    && retry.retry_on_status.contains(&status);
                if should_retry {
                    let delay = retry.delay_for_attempt(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(map_status(status, url));
            }
            Err(err) => {
                let timed_out = err.is_timeout();
                let connect = err.is_connect();
                let should_retry = retry.enabled
                    && attempt < retry.max_retries
                    && ((timed_out && retry.retry_on_timeout)
                        || (connect && retry.retry_on_connect));
                if should_retry {
                    let delay = retry.delay_for_attempt(attempt);
                    attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(err.into());
            }
        }
    }
}

/// GET a TSETMC CDN JSON endpoint and deserialize the unwrapped payload.
pub async fn tsetmc_get_json<T: DeserializeOwned>(
    client: &YfClient,
    path: &str,
) -> Result<T, YfError> {
    tsetmc_get_json_with(client, path, tsetmc_headers()).await
}

/// Like [`tsetmc_get_json`], but asks the server to close the connection afterwards.
///
/// `cdn.tsetmc.com` pins a keep-alive connection to one backend, and a backend with a
/// broken trade feed keeps failing; a fresh connection draws a backend again.
pub async fn tsetmc_get_json_fresh<T: DeserializeOwned>(
    client: &YfClient,
    path: &str,
) -> Result<T, YfError> {
    let mut headers = tsetmc_headers();
    headers.insert(CONNECTION, HeaderValue::from_static("close"));
    tsetmc_get_json_with(client, path, headers).await
}

async fn tsetmc_get_json_with<T: DeserializeOwned>(
    client: &YfClient,
    path: &str,
    headers: HeaderMap,
) -> Result<T, YfError> {
    let url = client.tsetmc_base().join(path.trim_start_matches('/'))?;
    let response = send_with_retry(client, &url, headers).await?;
    let bytes = response.bytes().await?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|err| YfError::InvalidData(format!("non-utf8 body: {err}")))?;
    if looks_blocked(text) {
        return Err(YfError::Blocked(url.as_str().to_owned()));
    }
    let value: serde_json::Value = serde_json::from_str(text)?;
    unwrap_envelope(value)
}

/// GET text from an absolute URL or a path relative to the TSETMC legacy base.
pub async fn tsetmc_get_text(client: &YfClient, url_or_path: &str) -> Result<String, YfError> {
    let url = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        Url::parse(url_or_path)?
    } else {
        client
            .tsetmc_old_base()
            .join(url_or_path.trim_start_matches('/'))?
    };
    get_text(client, &url).await
}

/// GET JSON from an absolute URL (no TSETMC envelope unwrap unless single-key).
pub async fn get_json<T: DeserializeOwned>(client: &YfClient, url: &Url) -> Result<T, YfError> {
    read_json(client, url, default_headers(), None).await
}

/// GET JSON with extra headers (API keys). Default `Accept` headers fill any gaps.
pub async fn get_json_headers<T: DeserializeOwned>(
    client: &YfClient,
    url: &Url,
    headers: HeaderMap,
) -> Result<T, YfError> {
    read_json(client, url, merge_headers(headers), None).await
}

/// POST a JSON body and decode the JSON response.
pub async fn post_json<T: DeserializeOwned>(
    client: &YfClient,
    url: &Url,
    body: &serde_json::Value,
    headers: HeaderMap,
) -> Result<T, YfError> {
    read_json(client, url, merge_headers(headers), Some(body)).await
}

fn merge_headers(mut headers: HeaderMap) -> HeaderMap {
    for (name, value) in default_headers() {
        if let Some(name) = name {
            headers.entry(name).or_insert(value);
        }
    }
    headers
}

async fn read_json<T: DeserializeOwned>(
    client: &YfClient,
    url: &Url,
    headers: HeaderMap,
    body: Option<&serde_json::Value>,
) -> Result<T, YfError> {
    let response = send_with_body(client, url, headers, body).await?;
    let bytes = response.bytes().await?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|err| YfError::InvalidData(format!("non-utf8 body: {err}")))?;
    if looks_blocked(text) {
        return Err(YfError::Blocked(url.as_str().to_owned()));
    }
    serde_json::from_str(text).map_err(Into::into)
}

/// GET raw text from an absolute URL.
pub async fn get_text(client: &YfClient, url: &Url) -> Result<String, YfError> {
    get_text_with(client, url, false).await
}

/// GET raw text, optionally through the SCI client (accepts the incomplete SCI chain).
pub async fn get_text_with(
    client: &YfClient,
    url: &Url,
    use_sci_client: bool,
) -> Result<String, YfError> {
    let http = if use_sci_client {
        client.sci_http()
    } else {
        client.http()
    };
    let response = send_with_retry_http(client, http, url, default_headers()).await?;
    let text = response.text().await?;
    if looks_blocked(&text) {
        return Err(YfError::Blocked(url.as_str().to_owned()));
    }
    Ok(text)
}

/// GET raw bytes (SCI workbook download uses the SCI HTTP client).
pub async fn get_bytes(
    client: &YfClient,
    url: &Url,
    use_sci_client: bool,
) -> Result<Vec<u8>, YfError> {
    let http = if use_sci_client {
        client.sci_http()
    } else {
        client.http()
    };
    let response = send_with_retry_http(client, http, url, default_headers()).await?;
    Ok(response.bytes().await?.to_vec())
}

fn unwrap_envelope<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, YfError> {
    let payload = match value {
        serde_json::Value::Object(map) if map.len() == 1 => {
            map.into_iter().next().map(|(_, v)| v).unwrap_or_default()
        }
        other => other,
    };
    serde_json::from_value(payload).map_err(Into::into)
}
