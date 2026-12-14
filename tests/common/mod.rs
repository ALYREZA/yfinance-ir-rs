//! Shared helpers for offline httpmock tests.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use httpmock::Method::GET;
use httpmock::MockServer;
use url::Url;
use yfinance_ir_rs::{RetryConfig, YfClient, YfClientBuilder};

pub fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

pub fn load_fixture(name: &str) -> String {
    fs::read_to_string(fixture_path(name)).unwrap_or_else(|err| {
        panic!("failed to read fixture {name}: {err}");
    })
}

pub fn setup_tsetmc_client(server: &MockServer) -> YfClient {
    let base = Url::parse(&server.base_url()).expect("mock base url");
    YfClientBuilder::default()
        .tsetmc_base(base)
        .min_interval(std::time::Duration::ZERO)
        .retry_config(RetryConfig {
            enabled: false,
            ..RetryConfig::default()
        })
        .build()
        .expect("mock client")
}

pub fn mock_tsetmc_json(server: &MockServer, path: &str, fixture: &str) {
    let body = load_fixture(fixture);
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    server.mock(|when, then| {
        when.method(GET).path(path);
        then.status(200)
            .header("content-type", "application/json")
            .body(body);
    });
}

/// Percent-encode a path segment the same way the library does.
pub fn encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*b));
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}
