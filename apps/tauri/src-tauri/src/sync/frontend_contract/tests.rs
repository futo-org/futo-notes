//! Tests for the frontend sync contract.
use super::*;
use futo_notes_sync::{ConnectedState, E2eeObjectMapEntry};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const UPDATE_CONTRACT_ENV: &str = "FUTO_UPDATE_SYNC_CONTRACT";

fn generated_contract_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/features/sync/syncContract.generated.ts")
}

fn render_typescript_contract() -> String {
    use specta::TypeCollection;
    use specta_typescript::{BigIntExportBehavior, Typescript};

    let types = TypeCollection::default()
        .register::<E2eeConnectInput>()
        .register::<E2eeConnectOutput>()
        .register::<E2eeResumeInput>()
        .register::<E2eeStatusOutput>()
        .register::<SyncSummary>()
        .register::<WriteRefusalOutput>()
        .register::<OpenNoteRequestInput>()
        .register::<OpenNoteDispositionOutput>()
        .register::<SignInFlowOutput>()
        .register::<HostedSessionOutput>()
        .register::<SignInOutcomeOutput>()
        .register::<ReturnPageInput>()
        .register::<RegionOutput>()
        .register::<AccountOutput>()
        .register::<RevokeOutcomeOutput>()
        .register::<BillingStatusOutput>()
        .register::<PortalSurfaceOutput>()
        .register::<EntitlementOutcomeOutput>()
        .register::<SetupStepOutput>()
        .register::<RecoveryKeyToSaveOutput>()
        .register::<PairingCodeOutput>()
        .register::<ScannedPairingOutput>()
        .register::<PairingOutcomeOutput>()
        .register::<HostedErrorOutput>()
        .register::<InviteAccessOutput>()
        .register::<SessionKindOutput>()
        .register::<SessionAccessOutput>()
        .register::<ServerInfoOutput>()
        .register::<InviteOutput>()
        .register::<AccessSessionOutput>()
        .register::<InviteStatusOutput>()
        .register::<PendingInviteOutput>()
        .register::<AccessListOutput>()
        .register::<PairingLinksOutput>()
        .register::<PairingErrorOutput>();

    Typescript::default()
            // Tauri serializes u64/usize as JSON numbers; mirror that wire shape.
            .bigint(BigIntExportBehavior::Number)
            .header(
                "// GENERATED FILE — DO NOT EDIT.\n// Source: apps/tauri/src-tauri/src/sync/frontend_contract.rs.\n",
            )
            .export(&types)
            .expect("export sync contract to TypeScript")
}

fn connected_state() -> ConnectedState {
    let mut object_map = HashMap::new();
    object_map.insert(
        "alpha.md".to_owned(),
        E2eeObjectMapEntry {
            object_id: "oA".into(),
            version: 2,
            blob_key: "bkA".into(),
            hash: None,
            mtime_ms: None,
            size_bytes: None,
        },
    );
    let mut state = ConnectedState::new(
        "http://x".into(),
        "tok".into(),
        "uX".into(),
        "cY".into(),
        [1u8; 32],
    );
    state.object_map = object_map;
    state.max_version = 12;
    state.pull_cursor = 12;
    state
}

#[test]
fn disconnected_status_has_stable_defaults() {
    let status = E2eeStatusOutput::from_snapshot(None);
    assert!(!status.connected);
    assert_eq!(status.max_version, 0);
    assert_eq!(status.object_count, 0);
}

#[test]
fn connected_status_projects_session_fields() {
    let status = E2eeStatusOutput::from_snapshot(Some(connected_state()));
    assert!(status.connected);
    assert_eq!(status.max_version, 12);
    assert_eq!(status.object_count, 1);
    assert_eq!(status.collection_id.as_deref(), Some("cY"));
}

#[test]
fn wire_shapes_remain_camel_case() {
    let connect: E2eeConnectInput =
        serde_json::from_str(r#"{"serverUrl":"http://x","password":"p"}"#).unwrap();
    assert_eq!(connect.server_url, "http://x");
    let resume: E2eeResumeInput = serde_json::from_str(
        r#"{"serverUrl":"u","token":"t","userId":"id","collectionId":"c","password":"p"}"#,
    )
    .unwrap();
    assert_eq!(resume.user_id, "id");
    let summary = SyncSummary {
        uploaded: 1,
        downloaded: 2,
        deleted: 3,
        conflicts: 4,
        local_writes_applied: 2,
        failures: vec![SyncFailure {
            filename: "note.md".into(),
            kind: "upload".into(),
            status_code: Some(500),
        }],
        failure_message: Some("failure".into()),
        updated_ids: vec!["a".into()],
        deleted_ids: vec!["b".into()],
        peer_updated_ids: vec!["c".into()],
        peer_deleted_ids: vec!["d".into()],
        renamed: vec![RenamePair {
            from_id: "old".into(),
            to_id: "new".into(),
        }],
        write_refusal: Some(WriteRefusalOutput::SubscriptionRequired),
    };
    let json = serde_json::to_string(&summary).unwrap();
    // The refusal's own case names cross the wire verbatim; the frontend
    // switches on them.
    assert!(
        json.contains(r#""writeRefusal":"subscriptionRequired""#),
        "write refusal must cross as a camelCase tag: {json}"
    );
    for key in [
        "updatedIds",
        "peerUpdatedIds",
        "peerDeletedIds",
        "fromId",
        "toId",
        "failureMessage",
        "statusCode",
        "localWritesApplied",
        "writeRefusal",
    ] {
        assert!(
            json.contains(&format!("\"{key}\"")),
            "missing {key}: {json}"
        );
    }
}

/// The desktop projection is lossless, and stays lossless in lockstep with
/// the UniFFI one: both adapters destructure a fully populated engine
/// summary, so a new engine field cannot reach one shell family while
/// silently skipping the other. That asymmetry is exactly what let the
/// native summary carry only counters for eight months.
/// Twin: `futo_notes_ffi::sync::contract::projection_carries_every_engine_field`.
///
/// The trailing `..` covers only `SyncSummary`'s `pub(crate) decisions`
/// field, which this crate cannot name. It does mean a newly added engine
/// field no longer breaks this pattern, so the exhaustiveness tripwire now
/// lives where every field IS nameable:
/// `futo_notes_sync::sync::outcome::summary_shape_tests`.
#[test]
fn projection_carries_every_engine_field() {
    // Built from `default()` and then filled in, rather than with a struct
    // literal, for the same `pub(crate) decisions` reason.
    let engine = || {
        let mut summary = futo_notes_sync::SyncSummary::default();
        summary.uploaded = 1;
        summary.downloaded = 2;
        summary.deleted = 3;
        summary.conflicts = 4;
        summary.local_writes_applied = 5;
        summary.failures = vec![futo_notes_sync::SyncFailure {
            filename: "note.md".to_owned(),
            kind: futo_notes_sync::FailureKind::Upload,
            status_code: Some(500),
            // Journal-only: the projection below must NOT carry this.
            detail: Some("engine-internal cause".to_owned()),
        }];
        summary.updated_ids = vec!["updated".to_owned()];
        summary.deleted_ids = vec!["deleted".to_owned()];
        summary.peer_updated_ids = vec!["peer-updated".to_owned()];
        summary.peer_deleted_ids = vec!["peer-deleted".to_owned()];
        summary.renamed = vec![futo_notes_sync::RenamePair {
            from_id: "old".to_owned(),
            to_id: "new".to_owned(),
        }];
        summary.write_refusal = Some(futo_notes_sync::WriteRefusal::SubscriptionRequired);
        summary
    };
    let futo_notes_sync::SyncSummary {
        uploaded,
        downloaded,
        deleted,
        conflicts,
        local_writes_applied,
        failures,
        updated_ids,
        deleted_ids,
        peer_updated_ids,
        peer_deleted_ids,
        renamed,
        write_refusal,
        ..
    } = engine();

    let projected = SyncSummary::from(&engine());

    assert_eq!(projected.uploaded, uploaded as usize);
    assert_eq!(projected.downloaded, downloaded as usize);
    assert_eq!(projected.deleted, deleted as usize);
    assert_eq!(projected.conflicts, conflicts as usize);
    assert_eq!(
        projected.local_writes_applied,
        local_writes_applied as usize
    );
    assert_eq!(projected.failures.len(), failures.len());
    assert_eq!(projected.failures[0].kind, "upload");
    assert_eq!(projected.updated_ids, updated_ids);
    assert_eq!(projected.deleted_ids, deleted_ids);
    assert_eq!(projected.peer_updated_ids, peer_updated_ids);
    assert_eq!(projected.peer_deleted_ids, peer_deleted_ids);
    assert_eq!(projected.renamed.len(), renamed.len());
    assert_eq!(projected.renamed[0].from_id, renamed[0].from_id);
    assert_eq!(projected.renamed[0].to_id, renamed[0].to_id);
    assert_eq!(
        projected.write_refusal,
        write_refusal.map(WriteRefusalOutput::from)
    );
    assert_eq!(
        projected.write_refusal,
        Some(WriteRefusalOutput::SubscriptionRequired)
    );
}

/// The desktop projection of the open-note verb reaches every arm, and its
/// wire shape matches the flush disposition's (`{ kind, … }`) so the
/// frontend renders both through one shape. The decision table itself is
/// exhaustively tested in `futo-notes-sync::open_note`.
#[test]
fn open_note_disposition_projects_every_arm_as_a_tagged_union() {
    use futo_notes_sync::{KeepDraftReason, OpenNoteDisposition};

    let json = |disposition: OpenNoteDisposition| {
        serde_json::to_string(&OpenNoteDispositionOutput::from(disposition)).unwrap()
    };

    assert_eq!(json(OpenNoteDisposition::Leave), r#"{"kind":"leave"}"#);
    assert_eq!(
        json(OpenNoteDisposition::Adopt {
            content: "peer".into()
        }),
        r#"{"kind":"adopt","content":"peer"}"#
    );
    assert_eq!(
        json(OpenNoteDisposition::DeferAdopt),
        r#"{"kind":"deferAdopt"}"#
    );
    assert_eq!(
        json(OpenNoteDisposition::FollowRename {
            to_id: "Note (2)".into()
        }),
        r#"{"kind":"followRename","toId":"Note (2)"}"#
    );
    assert_eq!(
        json(OpenNoteDisposition::KeepDraft {
            base: "peer".into(),
            reason: KeepDraftReason::Diverged,
        }),
        r#"{"kind":"keepDraft","base":"peer","reason":"diverged"}"#
    );
    assert_eq!(json(OpenNoteDisposition::Close), r#"{"kind":"close"}"#);
}

/// The frontend's gathered facts survive the camelCase wire hop intact —
/// a silently-dropped `renamedTo` or `editedDuringCycle` would flip the
/// verdict rather than fail loudly.
#[test]
fn open_note_request_deserializes_from_the_camel_case_wire_shape() {
    let input: OpenNoteRequestInput = serde_json::from_str(
        r#"{"id":"Note","base":"b","draft":"d","renamedTo":"Note (2)",
                "editorFocused":true,"editedDuringCycle":true}"#,
    )
    .unwrap();
    assert_eq!(input.id, "Note");
    let facts = input.with_disk(None);
    assert_eq!(facts.base, "b");
    assert_eq!(facts.draft, "d");
    assert_eq!(facts.disk, None);
    assert_eq!(facts.renamed_to.as_deref(), Some("Note (2)"));
    assert!(facts.editor_focused);
    assert!(facts.edited_during_cycle);
}

#[test]
fn generated_typescript_contract_is_current() {
    let path = generated_contract_path();
    let generated = render_typescript_contract();
    if std::env::var_os(UPDATE_CONTRACT_ENV).is_some() {
        fs::write(&path, generated).expect("write generated sync contract");
        return;
    }

    let current = fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        current,
        generated,
        "{} is stale; run `just sync-contract`",
        path.display()
    );
}

/// The pairing screens switch on these names; the engine's variants all reach
/// the frontend as `kind` tags, and access crosses as the server spells it.
#[test]
fn agent_pairing_wire_shapes_are_tagged_and_camel_case() {
    let session = futo_notes_sync::AccessSession {
        id: "s1".into(),
        kind: futo_notes_sync::SessionKind::Agent,
        access: futo_notes_sync::SessionAccess::Write,
        device_name: Some("dots agent".into()),
        created_at: "2026-11-19T14:14:00Z".into(),
        last_used_at: "2026-11-19T14:15:00Z".into(),
        expires_at: "2027-02-17T14:15:00Z".into(),
        ip: Some("203.0.113.24".into()),
        user_agent: "futo-notes-cli".into(),
        current: false,
        removable: true,
    };
    let used = serde_json::to_value(InviteStatusOutput::from(
        futo_notes_sync::InviteStatus::Used {
            session: Some(session),
        },
    ))
    .unwrap();
    assert_eq!(used["kind"], "used");
    assert_eq!(used["session"]["kind"], "agent");
    assert_eq!(used["session"]["access"], "write");
    assert_eq!(used["session"]["deviceName"], "dots agent");
    assert_eq!(used["session"]["lastUsedAt"], "2026-11-19T14:15:00Z");
    assert_eq!(used["session"]["userAgent"], "futo-notes-cli");
    assert_eq!(used["session"]["removable"], true);
    assert_eq!(
        serde_json::to_value(InviteStatusOutput::from(
            futo_notes_sync::InviteStatus::Expired
        ))
        .unwrap()["kind"],
        "expired"
    );

    let access: InviteAccessOutput = serde_json::from_str(r#""read""#).unwrap();
    assert_eq!(
        futo_notes_sync::PairingAccess::from(access),
        futo_notes_sync::PairingAccess::Read
    );

    for (error, kind) in [
        (futo_notes_sync::PairingError::ServerTooOld, "serverTooOld"),
        (futo_notes_sync::PairingError::NotConnected, "notConnected"),
        (futo_notes_sync::PairingError::Forbidden, "forbidden"),
        (
            futo_notes_sync::PairingError::AccessRemoved,
            "accessRemoved",
        ),
        (futo_notes_sync::PairingError::SignInAgain, "signInAgain"),
    ] {
        assert_eq!(
            serde_json::to_value(PairingErrorOutput::from(error)).unwrap()["kind"],
            kind
        );
    }
    let network = serde_json::to_value(PairingErrorOutput::from(
        futo_notes_sync::PairingError::Network("offline".into()),
    ))
    .unwrap();
    assert_eq!(network["kind"], "network");
    assert_eq!(network["reason"], "offline");

    let links = serde_json::to_value(PairingLinksOutput::current()).unwrap();
    assert_eq!(links["inviteMinutes"], 30);
    assert_eq!(links["serverUpdateUrl"], futo_notes_sync::SERVER_UPDATE_URL);
}
