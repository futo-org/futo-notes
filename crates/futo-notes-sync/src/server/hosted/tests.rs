//! The hosted refusals and bodies, pinned against the contract.

use super::account::AccountBody;
use super::billing::BillingBody;
use super::*;

#[test]
fn path_segments_are_percent_encoded() {
    assert_eq!(urlencoding("A-Za_z0.9~"), "A-Za_z0.9~");
    assert_eq!(urlencoding("a/b?c#d"), "a%2Fb%3Fc%23d");
}

/// Pinned against `docs/openapi-hosted.yaml` `Billing`: an account that
/// never subscribed has `null` subscription fields and still a token.
#[test]
fn the_billing_body_parses_field_for_field() {
    let body: BillingBody = serde_json::from_str(
        r#"{"entitled":false,"status":null,"source":null,"product_id":null,
            "expires_at":null,"grace_until":null,"will_renew":false,
            "store_account_token":"0195d2b4-7c3a-7cc0-8000-000000000001",
            "rails":{"web":true,"app_store":false,"play":true}}"#,
    )
    .unwrap();
    let billing = BillingStatus::from(body);
    assert!(!billing.entitled);
    assert_eq!(billing.status, None);
    assert_eq!(billing.source, None);
    assert_eq!(
        billing.store_account_token,
        "0195d2b4-7c3a-7cc0-8000-000000000001"
    );
    assert_eq!(
        billing.rails,
        BillingRails {
            web: true,
            app_store: false,
            play: true
        }
    );
}

#[test]
fn a_store_subscription_says_where_it_is_managed() {
    let body: BillingBody = serde_json::from_str(
        r#"{"entitled":true,"status":"grace","source":"app_store",
            "product_id":"futo.notes.sync.monthly","expires_at":"2026-12-01T00:00:00Z",
            "grace_until":"2026-12-17T00:00:00Z","will_renew":true,
            "store_account_token":"t","rails":{"web":true,"app_store":true,"play":true}}"#,
    )
    .unwrap();
    let billing = BillingStatus::from(body);
    assert_eq!(billing.source, Some(BillingSource::AppStore));
    assert_eq!(billing.status.as_deref(), Some("grace"));
    assert_eq!(billing.grace_until.as_deref(), Some("2026-12-17T00:00:00Z"));
    assert!(billing.will_renew);
}

/// `GET /api/account` carries the identity provider's subject beside the
/// user, which the account page checks the browser against. A server from
/// before it still reads as an account, with no subject.
#[test]
fn the_account_carries_its_subject() {
    let body = |sub: &str| {
        format!(
            r#"{{"user":{{"id":"u1","email":"a@futo.org","name":"A"}}{sub},
                "region":null,"deletion":null,
                "usage":{{"collections":0,"blobs":0,"stored_bytes":0}}}}"#
        )
    };
    let account =
        Account::from(serde_json::from_str::<AccountBody>(&body(r#","sub":"user_2abc""#)).unwrap());
    assert_eq!(account.user_id, "u1");
    assert_eq!(account.sub, "user_2abc");
    let older = Account::from(serde_json::from_str::<AccountBody>(&body("")).unwrap());
    assert_eq!(older.sub, "");
}

fn refused(status: u16, body: serde_json::Value) -> HostedError {
    let body: ErrorBody = serde_json::from_value(body).unwrap();
    Refusal {
        status,
        code: body.code,
        message: body.message.or(body.error).unwrap_or_default(),
        purge_at: body.purge_at,
    }
    .into_error()
}

/// Every code the hosted contract names for a client to act on reaches
/// its own variant; the message is never read to decide.
#[test]
fn refusals_are_named_by_status_and_code() {
    let hosted = |status: u16, code: &str| {
        refused(
            status,
            json!({"statusCode": status, "code": code, "message": "words", "requestId": "r"}),
        )
    };
    assert_eq!(hosted(401, "invalid_session"), HostedError::SignInAgain);
    assert_eq!(
        hosted(403, "reauthentication_required"),
        HostedError::ReauthenticationRequired
    );
    assert_eq!(hosted(409, "region_required"), HostedError::NoRegion);
    assert_eq!(hosted(409, "purge_started"), HostedError::PurgeStarted);
    assert_eq!(
        hosted(409, "already_subscribed"),
        HostedError::AlreadySubscribed
    );
    assert_eq!(hosted(409, "managed_by_store"), HostedError::ManagedByStore);
    assert_eq!(
        hosted(409, "store_subscription_owned_elsewhere"),
        HostedError::StoreSubscriptionOwnedElsewhere
    );
    assert_eq!(
        hosted(400, "invalid_purchase"),
        HostedError::InvalidPurchase
    );
    assert_eq!(hosted(400, "invalid_code"), HostedError::SignInExpired);
    assert_eq!(
        hosted(400, "code_verifier_mismatch"),
        HostedError::SignInExpired
    );
    assert_eq!(
        hosted(503, "billing_unavailable"),
        HostedError::BillingUnavailable
    );
    assert_eq!(
        hosted(500, "internal_error"),
        HostedError::Server("HTTP 500: words".into())
    );
}

/// The pending-deletion `403` keeps the sync shape everywhere and carries
/// its purge date, so nothing has to read the account to say when.
#[test]
fn a_pending_deletion_carries_its_purge_date() {
    assert_eq!(
        refused(
            403,
            json!({"code": "account_pending_deletion", "error": "account pending deletion",
                   "purge_at": "2026-12-17T00:00:00Z"}),
        ),
        HostedError::AccountPendingDeletion {
            purge_at: Some("2026-12-17T00:00:00Z".into())
        }
    );
}

/// The `402` is the sync shape (`{code, error}`), not the hosted one.
#[test]
fn a_payment_refusal_is_not_entitled_in_either_shape() {
    assert_eq!(
        refused(
            402,
            json!({"code": "subscription_required", "error": "subscription required"})
        ),
        HostedError::NotEntitled
    );
}
