//! Codex M7: every request is routed only to the model's strict zero-retention endpoints,
//! read from the zero-retention listing at request time, and nothing is sent without one.
#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use futo_notes_agent::{AgentEvent, FailureKind};
use serde_json::json;

async fn within_20s<F: std::future::Future>(body: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(20), body)
        .await
        .expect("the test timed out")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_names_only_strict_zero_retention_endpoints() {
    within_20s(async {
        let (_dir, store) = vault(&[]);
        let stand = stand(vec![text_reply(&["Hi."])]).await;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("hello".into()).unwrap();
        recorder
            .wait_for(|e| matches!(e, AgentEvent::Finished { .. }))
            .await;

        let provider = &stand.requests()[0]["provider"];
        assert_eq!(provider["only"], json!(["strict-provider"]), "{provider}");
        assert_eq!(
            provider["ignore"],
            json!(["retaining-provider"]),
            "{provider}"
        );
        assert_eq!(provider["zdr"], json!(true));
        assert_eq!(provider["data_collection"], json!("deny"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_with_no_strict_endpoint_sends_nothing() {
    within_20s(async {
        let (_dir, store) = vault(&[]);
        let stand = stand(vec![text_reply(&["Hi."])]).await;
        let only_retaining = json!({"data": [{"model_id": "test/model", "tag": "retaining",
            "safety_retention": true, "supported_parameters": ["tools"]}]});
        *stand.zdr.lock().unwrap() = only_retaining;
        let recorder = Arc::new(Recorder::default());
        let session = session(store, &stand, recorder.clone());
        session.send("hello".into()).unwrap();

        let AgentEvent::Error(failure) = recorder
            .wait_for(|e| matches!(e, AgentEvent::Error(_)))
            .await
        else {
            unreachable!()
        };
        assert_eq!(failure.kind, FailureKind::RoutingRefused, "{failure:?}");
        assert!(stand.requests().is_empty(), "{:?}", stand.requests());
    })
    .await;
}
