//! Choosing the region for the user: the fastest storage service that
//! answers, or the deployment's first region when none does.

use std::time::Duration;

use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::signed_in;
use crate::hosted::HostedSetup;

/// An address nothing listens on, so a request to it is refused at once.
const NOBODY_HOME: &str = "http://127.0.0.1:9";

/// A storage service whose `/readyz` answers after `delay`.
async fn storage(delay: Duration) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/readyz"))
        .respond_with(ResponseTemplate::new(200).set_delay(delay))
        .mount(&server)
        .await;
    server
}

/// An API offering `regions` (id, endpoint) in that order, which accepts
/// exactly one region choice: `expected`.
async fn api(regions: &[(&str, String)], expected: &str) -> MockServer {
    let server = MockServer::start().await;
    let listed: Vec<_> = regions
        .iter()
        .map(|(id, endpoint)| json!({ "id": id, "name": id, "description": "", "endpoint": endpoint }))
        .collect();
    Mock::given(method("GET"))
        .and(path("/api/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&listed))
        .mount(&server)
        .await;
    let endpoint = regions
        .iter()
        .find(|(id, _)| *id == expected)
        .map(|(_, endpoint)| endpoint.clone())
        .expect("the expected region is offered");
    Mock::given(method("PUT"))
        .and(path("/api/account/region"))
        .and(body_json(json!({ "region_id": expected })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "user": { "id": "user", "email": "person@standin.test", "name": "Stand-in Person" },
            "sub": "oidc-user",
            "region": { "id": expected, "name": expected, "description": "", "endpoint": endpoint },
            "deletion": null,
            "usage": { "collections": 0, "blobs": 0, "stored_bytes": 0 },
        })))
        .expect(1)
        .mount(&server)
        .await;
    server
}

/// The slow region is listed first and an unreachable one sits between, so
/// neither "the first region" nor "the first that answers" passes for
/// "the fastest".
#[tokio::test]
async fn the_fastest_region_that_answers_is_chosen() {
    let slow = storage(Duration::from_millis(300)).await;
    let fast = storage(Duration::ZERO).await;
    let api = api(
        &[
            ("slow", slow.uri()),
            ("down", NOBODY_HOME.to_owned()),
            ("fast", fast.uri()),
        ],
        "fast",
    )
    .await;
    let setup = HostedSetup::at(&api.uri()).unwrap();
    signed_in(&setup);

    let account = setup.choose_closest_region().await.expect("a region");

    assert_eq!(
        account.region.map(|region| region.id).as_deref(),
        Some("fast")
    );
}

/// With no storage service answering, the deployment's first region is the
/// account's: setup moves on rather than stopping on a network fault.
#[tokio::test]
async fn the_first_region_is_chosen_when_none_answers() {
    let api = api(
        &[
            ("first", NOBODY_HOME.to_owned()),
            ("second", NOBODY_HOME.to_owned()),
        ],
        "first",
    )
    .await;
    let setup = HostedSetup::at(&api.uri()).unwrap();
    signed_in(&setup);

    let account = setup.choose_closest_region().await.expect("a region");

    assert_eq!(
        account.region.map(|region| region.id).as_deref(),
        Some("first")
    );
}
