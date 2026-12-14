use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use serde_json::{json, Value};

use super::*;

mod address;
mod limits;
mod pages;
mod urls;

#[path = "../../../tests/common/http.rs"]
mod http;
use http::{web_server, Reply};

/// The mock server is on 127.0.0.1; every other address follows the real rule.
fn mock_or_public(ip: IpAddr) -> bool {
    ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || is_public(ip)
}

fn parsed(outcome: &WebOutcome) -> Value {
    serde_json::from_str(&outcome.result).unwrap()
}

fn error_of(outcome: &WebOutcome) -> String {
    parsed(outcome)["error"].as_str().unwrap_or("").to_owned()
}

async fn fetch(url: &str, offset: usize, allow: fetch::Allow) -> WebOutcome {
    let client = fetch_client(allow).unwrap();
    let request = FetchRequest {
        url: Url::parse(url).unwrap(),
        offset,
    };
    fetch_page(&client, request, allow).await
}
