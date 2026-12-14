//! Low-level HTTP helpers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::Response;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, HeaderMap, HeaderName, HeaderValue};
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

fn tsetmc_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("referer"),
        HeaderValue::from_static("https://www.tsetmc.com/"),
    );
    headers.insert(
        HeaderName::from_static("origin"),
        HeaderValue::from_static("https://www.tsetmc.com"),
    );
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/plain, */*"),
    );
    headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("fa,en;q=0.8"));
    headers
}

fn looks_blocked(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    BLOCK_MARKERS.iter().any(|marker| {
        if marker.is_ascii() {
            lower.contains(&marker.to_ascii_lowercase())
        } else {
            body.contains(marker)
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

async fn send_with_retry(
    client: &YfClient,
    url: &Url,
    headers: HeaderMap,
) -> Result<Response, YfError> {
    let retry: &RetryConfig = client.retry();
    let host = url.host_str().unwrap_or_default();
    let mut attempt = 0u32;

    loop {
        throttle(host, client.min_interval()).await;

        let request = client.http().get(url.clone()).headers(headers.clone());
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

/// GET a TSETMC CDN JSON endpoint and deserialize the unwrapped payload.
pub async fn tsetmc_get_json<T: DeserializeOwned>(
    client: &YfClient,
    path: &str,
) -> Result<T, YfError> {
    let url = client.tsetmc_base().join(path.trim_start_matches('/'))?;
    let response = send_with_retry(client, &url, tsetmc_headers()).await?;
    let bytes = response.bytes().await?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|err| YfError::InvalidData(format!("non-utf8 body: {err}")))?;
    if looks_blocked(text) {
        return Err(YfError::Blocked(url.as_str().to_owned()));
    }
    let value: serde_json::Value = serde_json::from_str(text)?;
    unwrap_envelope(value)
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
