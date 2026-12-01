//! The broker against a token endpoint that rotates the way the hosted API
//! does: each token's replacement is derived from it, presenting a token
//! whose replacement was never exchanged answers that same replacement, and
//! presenting one whose replacement was exchanged is reuse.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;

const FIRST: &str = "refresh-0";

fn successor(token: &str) -> String {
    format!("{token}+")
}

/// One device's secret store, logging every write in order.
#[derive(Default)]
struct Store {
    refresh: Mutex<Option<String>>,
    endpoint: Mutex<Option<String>>,
    vault_key: Mutex<Option<[u8; 32]>>,
    refuse_writes: std::sync::atomic::AtomicBool,
    log: Mutex<Vec<String>>,
}

impl Store {
    fn holding(token: &str) -> Arc<Self> {
        let store = Self::default();
        *store.refresh.lock().unwrap() = Some(token.to_owned());
        *store.vault_key.lock().unwrap() = Some([7; 32]);
        Arc::new(store)
    }

    fn refresh(&self) -> Option<String> {
        self.refresh.lock().unwrap().clone()
    }

    fn log(&self, entry: impl Into<String>) {
        self.log.lock().unwrap().push(entry.into());
    }
}

impl VaultSecrets for Store {
    fn vault_key(&self) -> Result<Option<[u8; 32]>, String> {
        Ok(*self.vault_key.lock().unwrap())
    }
    fn set_vault_key(&self, key: &[u8; 32]) -> Result<(), String> {
        *self.vault_key.lock().unwrap() = Some(*key);
        Ok(())
    }
    fn delete_vault_key(&self) -> Result<(), String> {
        *self.vault_key.lock().unwrap() = None;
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
        Ok(self.refresh())
    }
    fn set_storage_refresh_token(&self, token: &str) -> Result<(), String> {
        if self.refuse_writes.load(Ordering::SeqCst) {
            return Err("keychain locked".into());
        }
        self.log(format!("kept {token}"));
        *self.refresh.lock().unwrap() = Some(token.to_owned());
        Ok(())
    }
    fn delete_storage_refresh_token(&self) -> Result<(), String> {
        self.log("forgot refresh token");
        *self.refresh.lock().unwrap() = None;
        Ok(())
    }
    fn region_endpoint(&self) -> Result<Option<String>, String> {
        Ok(self.endpoint.lock().unwrap().clone())
    }
    fn set_region_endpoint(&self, endpoint: &str) -> Result<(), String> {
        *self.endpoint.lock().unwrap() = Some(endpoint.to_owned());
        Ok(())
    }
}

/// `POST /api/storage/token`, rotating like the hosted API.
struct TokenEndpoint {
    region: String,
    /// Tokens whose replacement has been exchanged.
    spent: Mutex<HashSet<String>>,
    /// The next this-many answers are committed and then lost.
    lose: AtomicUsize,
    exchanges: AtomicUsize,
    /// Answer every exchange with this refusal instead.
    refuse: Mutex<Option<(u16, &'static str)>>,
    /// A sign-in that stores this token while the exchange is in flight.
    signed_in_meanwhile: Mutex<Option<String>>,
    store: Arc<Store>,
}

impl Respond for TokenEndpoint {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.exchanges.fetch_add(1, Ordering::SeqCst);
        if let Some((status, code)) = *self.refuse.lock().unwrap() {
            return hosted_error(status, code);
        }
        let presented = request.body_json::<serde_json::Value>().unwrap()["refresh_token"]
            .as_str()
            .unwrap()
            .to_owned();
        self.store.log(format!("presented {presented}"));
        if let Some(token) = self.signed_in_meanwhile.lock().unwrap().take() {
            *self.store.refresh.lock().unwrap() = Some(token);
        }
        let mut spent = self.spent.lock().unwrap();
        if spent.contains(&successor(&presented)) {
            return hosted_error(401, "refresh_token_reused");
        }
        // Exchanging a token spends its predecessor's replacement, which is
        // this token: from here on, presenting the predecessor is reuse.
        spent.insert(presented.clone());
        if self
            .lose
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return ResponseTemplate::new(200).set_body_string("{\"access_tok");
        }
        let access = format!("access-for-{presented}");
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": access,
            "expires_at": "2999-01-01T00:00:00Z",
            "refresh_token": successor(&presented),
            "region": { "id": "us-east", "endpoint": self.region },
        }))
    }
}

fn hosted_error(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(serde_json::json!({
        "statusCode": status, "code": code, "message": code, "requestId": "r",
    }))
}

/// A blob read on the region that records what the store held when the
/// access token reached it.
struct Storage {
    store: Arc<Store>,
    reject_first: AtomicUsize,
}

impl Respond for Storage {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let bearer = request
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        self.store.log(format!(
            "storage saw {bearer} while holding {:?}",
            self.store.refresh()
        ));
        if self
            .reject_first
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return hosted_error(401, "invalid_token");
        }
        ResponseTemplate::new(200).set_body_bytes(b"ciphertext".to_vec())
    }
}

struct Rig {
    api: MockServer,
    _region: MockServer,
    store: Arc<Store>,
    tokens: Arc<TokenEndpoint>,
    http: Http,
    vault: PathBuf,
}

async fn rig() -> Rig {
    let api = MockServer::start().await;
    let region = MockServer::start().await;
    let store = Store::holding(FIRST);
    let tokens = Arc::new(TokenEndpoint {
        region: region.uri(),
        spent: Mutex::default(),
        lose: AtomicUsize::new(0),
        exchanges: AtomicUsize::new(0),
        refuse: Mutex::new(None),
        signed_in_meanwhile: Mutex::new(None),
        store: Arc::clone(&store),
    });
    Mock::given(method("POST"))
        .and(path("/api/storage/token"))
        .respond_with(ArcRespond(Arc::clone(&tokens)))
        .mount(&api)
        .await;
    Mock::given(method("GET"))
        .and(path("/blobs/user/blob"))
        .respond_with(Storage {
            store: Arc::clone(&store),
            reject_first: AtomicUsize::new(0),
        })
        .mount(&region)
        .await;
    let vault = std::env::temp_dir().join(format!("storage-broker-{}", uuid::Uuid::now_v7()));
    let clients = HttpClients::new().unwrap();
    let broker = StorageBroker::new(
        &api.uri(),
        clients.clone(),
        Arc::clone(&store) as Arc<dyn VaultSecrets>,
        &vault,
    );
    let http = clients.for_base(&api.uri()).unwrap().storage(Some(broker));
    Rig {
        api,
        _region: region,
        store,
        tokens,
        http,
        vault,
    }
}

struct ArcRespond(Arc<TokenEndpoint>);

impl Respond for ArcRespond {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.respond(request)
    }
}

impl Rig {
    fn broker(&self) -> &StorageBroker {
        self.http.storage.as_deref().unwrap()
    }

    fn log(&self) -> Vec<String> {
        self.store.log.lock().unwrap().clone()
    }
}

/// The ordering everything else rests on: the replacement is in the store
/// before the access token that came with it reaches storage.
#[tokio::test]
async fn the_rotated_token_is_kept_before_the_access_token_is_used() {
    let rig = rig().await;
    assert_eq!(rig.http.blob("user/blob", 10).await.unwrap(), b"ciphertext");
    assert_eq!(
        rig.log(),
        vec![
            "presented refresh-0".to_owned(),
            "kept refresh-0+".to_owned(),
            "storage saw Bearer access-for-refresh-0 while holding Some(\"refresh-0+\")".to_owned(),
        ]
    );
    assert_eq!(
        rig.store.endpoint.lock().unwrap().as_deref(),
        Some(rig._region.uri().as_str())
    );
}

/// The access token is reused while fresh: one exchange for many reads.
#[tokio::test]
async fn a_fresh_access_token_is_not_exchanged_again() {
    let rig = rig().await;
    for _ in 0..3 {
        rig.http.blob("user/blob", 10).await.unwrap();
    }
    assert_eq!(rig.tokens.exchanges.load(Ordering::SeqCst), 1);
}

/// A server that committed the rotation and lost the answer gets the same
/// token again, and answers it with the same replacement: no sign-out.
#[tokio::test]
async fn a_lost_answer_is_retried_with_the_same_token() {
    let rig = rig().await;
    rig.tokens.lose.store(1, Ordering::SeqCst);
    rig.http.blob("user/blob", 10).await.unwrap();
    assert_eq!(
        &rig.log()[..3],
        [
            "presented refresh-0",
            "presented refresh-0",
            "kept refresh-0+"
        ]
    );
    assert_eq!(rig.store.refresh().as_deref(), Some("refresh-0+"));
    assert!(rig.broker().take_stop().is_none());
}

/// Answers lost past the retries leave the stored token untouched, so the
/// next cycle presents it again rather than anything newer or older.
#[tokio::test]
async fn answers_lost_past_the_retries_keep_the_stored_token() {
    let rig = rig().await;
    rig.tokens.lose.store(EXCHANGE_ATTEMPTS, Ordering::SeqCst);
    let error = rig.http.blob("user/blob", 10).await.unwrap_err();
    assert_eq!(error.status, None);
    assert_eq!(rig.store.refresh().as_deref(), Some(FIRST));
    assert!(rig.broker().take_stop().is_none());

    rig.http.blob("user/blob", 10).await.unwrap();
    assert_eq!(rig.store.refresh().as_deref(), Some("refresh-0+"));
}

/// A secret store that refuses the replacement: the access token is never
/// used, the old token stays, and the next exchange gets the same
/// replacement back instead of being treated as reuse.
#[tokio::test]
async fn an_unkept_replacement_never_lets_the_access_token_through() {
    let rig = rig().await;
    rig.store.refuse_writes.store(true, Ordering::SeqCst);
    let error = rig.http.blob("user/blob", 10).await.unwrap_err();
    assert!(error.message.contains("keychain locked"), "{error}");
    assert!(
        !rig.log()
            .iter()
            .any(|entry| entry.starts_with("storage saw")),
        "storage was reached with an access token whose replacement was not kept: {:?}",
        rig.log()
    );
    assert_eq!(rig.store.refresh().as_deref(), Some(FIRST));

    rig.store.refuse_writes.store(false, Ordering::SeqCst);
    rig.http.blob("user/blob", 10).await.unwrap();
    assert_eq!(rig.store.refresh().as_deref(), Some("refresh-0+"));
}

/// Concurrent reads with no access token yet: one exchange between them.
/// Two would each keep a replacement, and the late one could restore a token
/// the server already counts as reuse.
#[tokio::test]
async fn concurrent_requests_share_one_exchange() {
    let rig = rig().await;
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let http = rig.http.clone();
        reads.spawn(async move { http.blob("user/blob", 10).await });
    }
    while let Some(read) = reads.join_next().await {
        read.unwrap().unwrap();
    }
    assert_eq!(rig.tokens.exchanges.load(Ordering::SeqCst), 1);
    assert_eq!(rig.store.refresh().as_deref(), Some("refresh-0+"));
}

/// Two brokers for the same vault (two sessions) still exchange one at a
/// time, each presenting what the store holds at that moment.
#[tokio::test]
async fn two_brokers_for_one_vault_never_present_a_spent_token() {
    let rig = rig().await;
    let other = StorageBroker::new(
        &rig.api.uri(),
        HttpClients::new().unwrap(),
        Arc::clone(&rig.store) as Arc<dyn VaultSecrets>,
        &rig.vault,
    );
    let second = HttpClients::new()
        .unwrap()
        .for_base(&rig.api.uri())
        .unwrap()
        .storage(Some(other));
    let (a, b) = tokio::join!(rig.http.blob("user/blob", 10), second.blob("user/blob", 10));
    a.unwrap();
    b.unwrap();
    assert_eq!(rig.tokens.exchanges.load(Ordering::SeqCst), 2);
    assert_eq!(rig.store.refresh().as_deref(), Some("refresh-0++"));
}

/// Storage refusing the access token is renewed once, then retried.
#[tokio::test]
async fn a_storage_401_renews_once_and_retries() {
    let api = MockServer::start().await;
    let region = MockServer::start().await;
    let store = Store::holding(FIRST);
    let tokens = Arc::new(TokenEndpoint {
        region: region.uri(),
        spent: Mutex::default(),
        lose: AtomicUsize::new(0),
        exchanges: AtomicUsize::new(0),
        refuse: Mutex::new(None),
        signed_in_meanwhile: Mutex::new(None),
        store: Arc::clone(&store),
    });
    Mock::given(method("POST"))
        .and(path("/api/storage/token"))
        .respond_with(ArcRespond(Arc::clone(&tokens)))
        .mount(&api)
        .await;
    Mock::given(method("GET"))
        .respond_with(Storage {
            store: Arc::clone(&store),
            reject_first: AtomicUsize::new(1),
        })
        .mount(&region)
        .await;
    let vault = std::env::temp_dir().join(format!("storage-broker-{}", uuid::Uuid::now_v7()));
    let clients = HttpClients::new().unwrap();
    let broker = StorageBroker::new(&api.uri(), clients.clone(), store.clone(), &vault);
    let http = clients.for_base(&api.uri()).unwrap().storage(Some(broker));

    assert_eq!(http.blob("user/blob", 10).await.unwrap(), b"ciphertext");
    assert_eq!(tokens.exchanges.load(Ordering::SeqCst), 2);
    assert_eq!(store.refresh().as_deref(), Some("refresh-0++"));
}

/// A device restored from a backup presents a token whose replacement was
/// already spent: reuse. It is told to sign in, and forgets only that token.
#[tokio::test]
async fn reuse_signs_in_again_and_keeps_the_vault_key() {
    let rig = rig().await;
    rig.http.blob("user/blob", 10).await.unwrap();
    rig.tokens
        .spent
        .lock()
        .unwrap()
        .insert(successor("refresh-0+"));
    *rig.broker().grant.lock().unwrap() = None;

    let error = rig.http.blob("user/blob", 10).await.unwrap_err();
    assert_eq!(error.code.as_deref(), Some("refresh_token_reused"));
    assert_eq!(rig.broker().take_stop(), Some(AccountStop::SessionRevoked));
    assert_eq!(rig.store.refresh(), None);
    assert_eq!(*rig.store.vault_key.lock().unwrap(), Some([7; 32]));
}

#[tokio::test]
async fn no_stored_token_is_a_sign_in_without_a_request() {
    let rig = rig().await;
    *rig.store.refresh.lock().unwrap() = None;
    rig.http.blob("user/blob", 10).await.unwrap_err();
    assert_eq!(rig.broker().take_stop(), Some(AccountStop::SessionRevoked));
    assert_eq!(rig.tokens.exchanges.load(Ordering::SeqCst), 0);
}

/// The two refusals that are about the account, by code.
#[tokio::test]
async fn account_refusals_are_latched_by_code() {
    for (status, code, stop) in [
        (409, "region_required", AccountStop::NoRegion),
        (
            403,
            "account_pending_deletion",
            AccountStop::PendingDeletion { purge_at: None },
        ),
        (401, "refresh_token_invalid", AccountStop::SessionRevoked),
    ] {
        let rig = rig().await;
        *rig.tokens.refuse.lock().unwrap() = Some((status, code));
        rig.http.blob("user/blob", 10).await.unwrap_err();
        assert_eq!(rig.broker().take_stop(), Some(stop.clone()), "{code}");
        assert!(rig.broker().take_stop().is_none(), "taking clears it");
        // Only a refused sign-in costs the stored token.
        let kept = rig.store.refresh().is_some();
        assert_eq!(kept, stop != AccountStop::SessionRevoked, "{code}");
    }
}

/// A sign-in that stores a new session's token while an exchange of the old
/// one is in flight keeps its token: the old chain's replacement is not
/// written over it, and its access token is never used.
#[tokio::test]
async fn a_sign_in_during_an_exchange_keeps_its_token() {
    let rig = rig().await;
    *rig.tokens.signed_in_meanwhile.lock().unwrap() = Some("new-session".into());
    rig.http.blob("user/blob", 10).await.unwrap_err();
    assert_eq!(rig.store.refresh().as_deref(), Some("new-session"));
    assert!(
        !rig.log()
            .iter()
            .any(|entry| entry.starts_with("storage saw")),
        "{:?}",
        rig.log()
    );
}

/// Storage refuses an upload with a read-only token (`403 write_not_allowed`,
/// an account without a subscription). Everything above sees the API's own
/// `402 subscription_required`, and a lapsed account costs one extra exchange
/// a cycle, not one a note — while the first cycle after subscribing gets a
/// token that writes.
#[tokio::test]
async fn a_read_only_token_is_a_lapsed_subscription_at_one_exchange_a_cycle() {
    let rig = rig().await;
    let writable = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let answers = Arc::clone(&writable);
    Mock::given(method("POST"))
        .and(path("/blobs"))
        .respond_with(move |_: &Request| {
            if answers.load(Ordering::SeqCst) {
                ResponseTemplate::new(201).set_body_json(serde_json::json!({ "receipt": "r" }))
            } else {
                hosted_error(403, "write_not_allowed")
            }
        })
        .mount(&rig._region)
        .await;
    let upload = || {
        rig.broker()
            .send_write(|http| http.request(Method::POST, "/blobs").body(vec![1]))
    };
    let exchanges = || rig.tokens.exchanges.load(Ordering::SeqCst);

    let refused = upload().await.unwrap_err();
    assert_eq!(refused.status, Some(402));
    assert!(refused.has_code("subscription_required"));
    assert_eq!(
        exchanges(),
        2,
        "the first grant, then one look for a writable one"
    );
    assert_eq!(upload().await.unwrap_err().status, Some(402));
    assert_eq!(
        exchanges(),
        2,
        "a second note in the same cycle exchanged again"
    );

    rig.broker().begin_cycle();
    assert_eq!(upload().await.unwrap_err().status, Some(402));
    assert_eq!(exchanges(), 3, "a new cycle looks once more");

    writable.store(true, Ordering::SeqCst);
    rig.broker().begin_cycle();
    assert_eq!(upload().await.expect("subscribed").status(), 201);
    assert_eq!(exchanges(), 4);
    assert!(
        rig.broker().take_stop().is_none(),
        "a lapse is not an account stop"
    );
}
