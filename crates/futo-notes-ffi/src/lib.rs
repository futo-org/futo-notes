mod editor;
pub use editor::editor_find_scan;
pub use editor::{editor_typed_code_block_language, editor_typed_code_block_name};
pub use editor::{toolbar_dismiss, toolbar_groups, ToolbarItemAction, ToolbarItemSpec};
pub use editor::{
    EditorAffinity, EditorBlockBoundary, EditorBlockCommand, EditorBlockDescription,
    EditorByteRange, EditorCodeBlockDescription, EditorCodeBlockHeader, EditorCodeLineDescription,
    EditorCodeLineMark, EditorComposition, EditorCorrespondence, EditorCorrespondenceKind,
    EditorDisplayByteOffset, EditorFindReport, EditorFindScanRequest, EditorFindScanResult,
    EditorInlineFormat, EditorInputAction, EditorLiftedBlock, EditorLinkDescription,
    EditorListDescription, EditorNoteRead, EditorParagraphKey, EditorProjection, EditorQuickOpen,
    EditorSaveStatus, EditorSemanticRun, EditorSessionError, EditorSourceByteOffset,
    EditorSourceByteRange, EditorToolbarCommand, EditorToolbarList, EditorToolbarSnapshot,
    EditorUtf16Range, EditorUtf16Replacement, EditorViewChange, NativeEditorSession,
};
pub use editor::{
    EditorDisplayMirror, EditorFindLanding, EditorFindSnapshot, EditorFindStep, EditorListMarker,
    EditorMirrorEdit, EditorMirrorError, EditorPendingEdits, EditorQuickView, EditorStyleSpan,
    EditorToolbarHighlights,
};
pub use editor::{
    EditorTableAlignment, EditorTableCell, EditorTableCommand, EditorTableControls,
    EditorTableDescription, EditorTableFocus, EditorTableKey, EditorTableOutcome,
};
mod agent;
mod license;
mod localization;
mod notes;
mod panic_reporter;
mod sync;

pub use agent::{
    chat_cached_model_sizes, chat_conversation_summary, chat_default_system_prompt,
    chat_fetch_model_sizes, chat_models, chat_reply_links, chat_sort_models, ChatConfig,
    ChatConversationCost, ChatConversationSummary, ChatDiffKind, ChatDiffLine, ChatError,
    ChatEvent, ChatFailure, ChatFailureKind, ChatItem, ChatListener, ChatModelInfo,
    ChatModelScores, ChatModelSize, ChatModelSort, ChatOperation, ChatOperationKind, ChatPhase,
    ChatProposal, ChatProposalStatus, ChatRecoveredOperation, ChatRecoveredOutcome, ChatReplyEnd,
    ChatReplyLink, ChatRunEnd, ChatSession, ChatSkippedNote, ChatUndoReport, ChatUsage,
};
pub use license::{
    license_app_icons_every_install_has, license_app_store_product_id, license_deep_link_scheme,
    license_enter_key, license_evaluate, license_evidence_includes, license_evidence_row_actions,
    license_handle_deep_link, license_includes, license_link_out, license_links, license_plate,
    license_purchase_surface, license_row_actions, license_surface_row_actions, BuySource,
    LicenseAcceptance, LicenseAction, LicenseDistribution, LicenseError, LicenseEvidence,
    LicenseInclusion, LicenseLinkOutcome, LicenseLinks, LicensePair, LicensePlate, LicensePlatform,
    LicensePurchaseSurface, LicenseStatus, LicenseView,
};
pub use localization::{localization_maximize_language_tag, localization_plural_category};
pub use notes::{
    extract_tags, extract_wikilinks, forbidden_title_characters, image_extensions, make_id,
    make_preview, make_rich_preview, max_title_length, sanitize_title, split_id, validate_title,
    vault_image_path, FlushDisposition, FlushDraftResult, MergedDraftResult, NoteBootstrap,
    NoteError, NoteIdParts, NoteMetadata, NoteMutation, NoteSnapshot, NoteSortKey, NoteSortOrder,
    NoteStore, SearchHit, SortDirection, TitleIssue, UpsertedNote,
};
pub use panic_reporter::install_rust_panic_reporter;
pub use sync::{
    classify_open_note, hosted_portal_surface, hosted_purchase_surface, hosted_redirect_uri,
    hosted_return_uri, hosted_server_url, hosted_subscription_product_id, probe_sign_in_flow,
    Account, AccountDeletion, AccountUsage, BillingRails, BillingSource, BillingStatus,
    ConnectInfo, EntitlementOutcome, HostedDistribution, HostedError, HostedPortalSurface,
    HostedPurchaseSurface, HostedSession, HostedSetupClient, KeepDraftReason, OpenNoteDisposition,
    OpenNoteFacts, RecoveryKeyToSave, Region, RenamePair, RevokeOutcome, SecretStoreError,
    SetupStep, SignInFlow, SyncClient, SyncError, SyncEventListener, SyncFailure, SyncStatus,
    SyncSummary, VaultSecretStore, WriteRefusal,
};
pub use sync::{
    pairing_cli_info_url, pairing_invite_minutes, pairing_server_update_url, server_info,
    set_device_identity, AccessList, AccessSession, Invite, InviteStatus, PairingAccess,
    PairingError, PendingInvite, ServerInfo, SessionAccess, SessionKind,
};

uniffi::setup_scaffolding!();
