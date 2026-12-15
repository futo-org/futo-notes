//! R4: what a hosted push does when the API refuses its storage receipt, and
//! when an answer is lost. Every test drives the real push against an API and
//! a region that log, on one timeline, each checkpoint save and each request,
//! so "saved before used" is asserted as an order rather than inferred.

use std::sync::Mutex;

use crate::hosted::VaultSecrets;
use crate::server::{HttpClients, StorageBroker};

use super::*;

type Log = Arc<Mutex<Vec<String>>>;

struct Secrets(Mutex<Option<String>>);

impl VaultSecrets for Secrets {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        Ok(None)
    }
    fn set_vault_key(&self, _: &[u8; 32]) -> Result<(), String> {
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), String> {
        Ok(())
    }
    fn session_token(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_session_token(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_session_token(&self) -> Result<(), String> {
        Ok(())
    }
    fn delete_sync_password(&self) -> Result<(), String> {
        Ok(())
    }
    fn storage_refresh_token(&self) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(token.to_owned());
        Ok(())
    }
}

/// How the API answers the n-th claim (0-based); anything past the list is
/// a plain `201`.
#[derive(Clone, Copy)]
enum Claim {
    Created,
    /// `201` committed, answer lost on the way back.
    Lost,
    ReceiptUsed,
    ReceiptExpired,
    PendingDeletion,
}

struct Hosted {
    api: MockServer,
    _region: MockServer,
    log: Log,
    uploads: Arc<AtomicUsize>,
    root: TempRoot,
}

async fn hosted(claims: Vec<Claim>) -> Hosted {
    let api = MockServer::start().await;
    let region = MockServer::start().await;
    let log: Log = Arc::default();
    let uploads = Arc::new(AtomicUsize::new(0));

    let endpoint = region.uri();
    Mock::given(method("POST"))
        .and(path("/api/storage/token"))
        .respond_with(move |_: &Request| {
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "access",
                "expires_at": "2999-01-01T00:00:00Z",
                "refresh_token": "refresh",
                "region": { "id": "us-east", "endpoint": endpoint },
            }))
        })
        .mount(&api)
        .await;

    let counted = Arc::clone(&uploads);
    let upload_log = Arc::clone(&log);
    Mock::given(method("POST"))
        .and(path("/blobs"))
        .and(header("authorization", "Bearer access"))
        .respond_with(move |request: &Request| {
            let n = counted.fetch_add(1, Ordering::SeqCst);
            upload_log.lock().unwrap().push(format!("upload {n}"));
            ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "key": format!("user/blob-{n}"),
                "size": request.body.len(),
                "receipt": format!("receipt-{n}"),
            }))
        })
        .mount(&region)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/collections/collection/objects"))
        .respond_with(claims_answered(claims, Arc::clone(&log)))
        .mount(&api)
        .await;

    Hosted {
        api,
        _region: region,
        log,
        uploads,
        root: TempRoot::new(),
    }
}

/// The API's object create: the n-th claim (0-based) answered as `claims`
/// says, anything past the list a plain `201`. Outcomes are recorded per
/// Mutation-Id the way the API does: a replayed id gets its first answer
/// back, a definitive 409 included.
fn claims_answered(
    claims: Vec<Claim>,
    log: Log,
) -> impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static {
    let recorded: Mutex<HashMap<String, ResponseTemplate>> = Mutex::default();
    let claimed = AtomicUsize::new(0);
    move |request: &Request| {
        let mid = request.headers["mutation-id"].to_str().unwrap().to_owned();
        let receipt = request.body_json::<serde_json::Value>().unwrap()["receipt"]
            .as_str()
            .unwrap()
            .to_owned();
        log.lock()
            .unwrap()
            .push(format!("claim {mid} with {receipt}"));
        if let Some(replay) = recorded.lock().unwrap().get(&mid) {
            return replay.clone();
        }
        let n = claimed.fetch_add(1, Ordering::SeqCst);
        let created = |replayed: bool| {
            ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "object": {
                    "id": format!("object-{mid}"),
                    "version": 1,
                    "change_seq": 1,
                    "blob_key": receipt.replace("receipt-", "user/blob-"),
                    "updated_at": "2026-11-17T00:00:00Z",
                },
                "collectionVersion": 1,
                "replayed": replayed,
            }))
        };
        let refusal = |status: u16, code: &str, error: &str| {
            ResponseTemplate::new(status)
                .set_body_json(serde_json::json!({ "code": code, "error": error }))
        };
        match claims.get(n).copied().unwrap_or(Claim::Created) {
            Claim::Created => {
                let (replay, answer) = (created(true), created(false));
                recorded.lock().unwrap().insert(mid, replay);
                answer
            }
            Claim::Lost => {
                let replay = created(true);
                recorded.lock().unwrap().insert(mid, replay);
                ResponseTemplate::new(201).set_body_string("{\"object\": {\"id")
            }
            Claim::ReceiptUsed => {
                let used = refusal(409, "receipt_used", "receipt already used");
                recorded.lock().unwrap().insert(mid, used.clone());
                used
            }
            // A rejected receipt records nothing: the id stays free.
            Claim::ReceiptExpired => refusal(400, "receipt_expired", "invalid receipt"),
            Claim::PendingDeletion => {
                refusal(403, "account_pending_deletion", "account pending deletion")
            }
        }
    }
}

impl Hosted {
    fn state(&self) -> ConnectedState {
        let mut state = connected();
        state.base_url = self.api.uri();
        state.storage = Some(StorageBroker::new(
            &self.api.uri(),
            HttpClients::new().unwrap(),
            Arc::new(Secrets(Mutex::new(Some("refresh".into())))),
            self.root.path(),
        ));
        state
    }

    /// Saves the real checkpoint and logs which create ids it now holds.
    fn saver(&self) -> impl Fn(&Path, &mut ConnectedState) -> Result<(), String> + Send + Sync {
        let log = Arc::clone(&self.log);
        move |root, state| {
            checkpoint::save(root, state)?;
            let mut ids = state
                .pending_creates
                .values()
                .map(|pending| pending.mutation_id.clone())
                .collect::<Vec<_>>();
            ids.sort();
            log.lock().unwrap().push(format!("saved {ids:?}"));
            Ok(())
        }
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn write(&self, name: &str, content: &str) {
        std::fs::write(self.root.path().join(name), content).unwrap();
    }

    async fn push(
        &self,
        state: &ConnectedState,
    ) -> Result<(SyncSummary, ConnectedState), SyncErrorKind> {
        push_with_checkpoint(
            state,
            self.root.path(),
            &no_progress,
            &no_pre_write,
            &self.saver(),
        )
        .await
        .map_err(|failure| failure.kind)
    }
}

fn claims_of(log: &[String]) -> Vec<String> {
    log.iter()
        .filter_map(|entry| entry.strip_prefix("claim "))
        .map(|claim| claim.split(' ').next().unwrap().to_owned())
        .collect()
}

/// `receipt_used`: a fresh upload under a fresh Mutation-Id — and the fresh id
/// is in the checkpoint before the request that carries it leaves.
#[tokio::test]
async fn a_spent_receipt_moves_to_a_new_mutation_id_saved_before_it_is_sent() {
    let hosted = hosted(vec![Claim::ReceiptUsed]).await;
    hosted.write("note.md", "hello");

    let (summary, after) = hosted.push(&hosted.state()).await.expect("push");

    let log = hosted.log();
    let claims = claims_of(&log);
    assert_eq!(claims.len(), 2, "{log:#?}");
    let (old, new) = (&claims[0], &claims[1]);
    assert_ne!(old, new, "retried under the spent id: {log:#?}");
    let saved_new = log
        .iter()
        .position(|entry| entry == &format!("saved [{new:?}]"))
        .unwrap_or_else(|| panic!("the new id was never saved: {log:#?}"));
    let sent_new = log
        .iter()
        .position(|entry| entry.starts_with(&format!("claim {new}")))
        .unwrap();
    assert!(saved_new < sent_new, "sent before saved: {log:#?}");
    assert_eq!(hosted.uploads.load(Ordering::SeqCst), 2, "no fresh upload");
    assert_eq!(summary.uploaded, 1);
    assert!(after.pending_creates.is_empty());
    assert_eq!(
        after.object_map["note.md"].object_id,
        format!("object-{new}")
    );
}

/// A new id that cannot be saved is never sent, and the note keeps the id
/// the checkpoint on disk holds.
#[tokio::test]
async fn a_new_mutation_id_that_cannot_be_saved_is_never_sent() {
    let hosted = hosted(vec![Claim::ReceiptUsed]).await;
    hosted.write("note.md", "hello");
    let saves = AtomicUsize::new(0);
    let log = Arc::clone(&hosted.log);
    // The first save (the create's own identity) lands; the rotation's fails.
    let saver = move |root: &Path, state: &mut ConnectedState| {
        if saves.fetch_add(1, Ordering::SeqCst) >= 1 {
            log.lock().unwrap().push("save failed".into());
            return Err("disk full".to_owned());
        }
        checkpoint::save(root, state)
    };

    let Err(failure) = push_with_checkpoint(
        &hosted.state(),
        hosted.root.path(),
        &no_progress,
        &no_pre_write,
        &saver,
    )
    .await
    else {
        panic!("the push went on with an id the checkpoint does not hold");
    };

    assert!(matches!(failure.kind, SyncErrorKind::Io(_)));
    let claims = claims_of(&hosted.log());
    assert_eq!(claims.len(), 1, "{:#?}", hosted.log());
    assert_eq!(
        failure.state.pending_creates["note.md"].mutation_id, claims[0],
        "memory moved to an id the disk does not hold"
    );
}

/// A receipt refused as spent twice over is not chased further.
#[tokio::test]
async fn a_receipt_spent_again_after_rotating_stops_the_push() {
    let hosted = hosted(vec![Claim::ReceiptUsed, Claim::ReceiptUsed]).await;
    hosted.write("note.md", "hello");
    let error = hosted.push(&hosted.state()).await.unwrap_err();
    assert!(matches!(error, SyncErrorKind::ReceiptUsed), "{error:?}");
    assert_eq!(claims_of(&hosted.log()).len(), 2);
}

/// `receipt_expired`: a fresh upload under the same id — no rotation, because
/// a rejected receipt records nothing against the id.
#[tokio::test]
async fn an_expired_receipt_is_uploaded_again_under_the_same_id() {
    let hosted = hosted(vec![Claim::ReceiptExpired]).await;
    hosted.write("note.md", "hello");

    let (summary, after) = hosted.push(&hosted.state()).await.expect("push");

    let claims = claims_of(&hosted.log());
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[0], claims[1]);
    assert_eq!(hosted.uploads.load(Ordering::SeqCst), 2);
    assert_eq!(summary.uploaded, 1);
    assert!(after.pending_creates.is_empty());
}

/// A lost answer is not a refusal: the id is kept, the next push replays it,
/// and exactly one object exists. Rotating here would create the note twice.
#[tokio::test]
async fn a_lost_create_answer_replays_the_same_id_and_creates_once() {
    let hosted = hosted(vec![Claim::Lost]).await;
    hosted.write("note.md", "hello");

    let (first, after_first) = hosted.push(&hosted.state()).await.expect("push");
    assert_eq!(first.uploaded, 0);
    let kept = after_first.pending_creates["note.md"].mutation_id.clone();

    let (second, after_second) = hosted.push(&after_first).await.expect("push");

    let claims = claims_of(&hosted.log());
    assert_eq!(claims, vec![kept.clone(), kept.clone()]);
    assert_eq!(second.uploaded, 1);
    assert!(after_second.pending_creates.is_empty());
    assert_eq!(
        after_second.object_map["note.md"].object_id,
        format!("object-{kept}")
    );
}

/// A pending deletion met on the first claim ends the push there, as the
/// error it is, instead of uploading every other note to be refused too.
#[tokio::test]
async fn a_pending_deletion_stops_the_push_at_the_first_refusal() {
    let hosted = hosted(vec![Claim::PendingDeletion; 3]).await;
    for name in ["a.md", "b.md", "c.md"] {
        hosted.write(name, name);
    }
    let error = hosted.push(&hosted.state()).await.unwrap_err();
    assert!(matches!(
        error,
        SyncErrorKind::AccountPendingDeletion { .. }
    ));
    assert_eq!(claims_of(&hosted.log()).len(), 1);
}

/// The regional transport never reaches the self-hosted byte routes.
#[tokio::test]
async fn a_regional_vault_never_posts_bytes_to_the_api() {
    let hosted = hosted(Vec::new()).await;
    hosted.write("a.md", "a");
    hosted.write("b.md", "b");
    hosted.push(&hosted.state()).await.expect("push");
    let requests = hosted.api.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|request| !request.url.path().contains("blob-objects")),
        "{:?}",
        requests.iter().map(|r| r.url.path()).collect::<Vec<_>>()
    );
}
