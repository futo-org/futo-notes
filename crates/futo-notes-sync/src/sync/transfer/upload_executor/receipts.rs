//! What a hosted write does when the API refuses its storage receipt.
//!
//! The transport has already handled the refusals a fresh upload fixes
//! (`receipt_invalid`, `receipt_expired`: upload again, claim again under the
//! same Mutation-Id). What reaches here is the one it may not fix on its own:
//!
//! **`receipt_used`.** The API records a definitive `409` against the
//! Mutation-Id that carried it, so retrying under that id would only replay
//! the refusal; it has to be a fresh upload under a **fresh** Mutation-Id.
//! That is safe only because of the order the API checks in: a Mutation-Id
//! that ever committed a create is answered from its record before the
//! receipt is looked at, so `receipt_used` proves the old id never created
//! anything. And it is crash-safe only if the new id reaches the checkpoint
//! before the request that uses it — otherwise a crash after the create lands
//! leaves the old id on disk, and the next cycle creates the note twice.
//!
//! A lost answer never comes through here: it carries no code, settles as a
//! plain failure, and the next attempt replays the same Mutation-Id.

use crate::checkpoint::PendingCreate;
use crate::sync::push::PushContext;
use crate::sync::transfer::http_transport::dispatch_one_upload;
use crate::sync::transfer::{CandidateResult, CompletedUpload, UploadCandidate, UploadTarget};
use crate::sync::SyncErrorKind;

/// Settles a write's receipt refusal, handing back any other result as is.
/// A refusal that survives its prescribed retry stops the push: it says
/// something about the account or the service, not about this note, and every
/// note after it would meet it too.
pub(in crate::sync) async fn settle_receipts(
    context: &mut PushContext<'_>,
    (candidate, result): CompletedUpload,
) -> Result<CompletedUpload, SyncErrorKind> {
    match result {
        CandidateResult::ReceiptInvalid => Err(SyncErrorKind::ReceiptInvalid),
        CandidateResult::ReceiptUsed => {
            let candidate = rotate_create_identity(context, candidate)?;
            let (candidate, result) =
                dispatch_one_upload(context.http, &context.state.collection_id, candidate).await;
            match result {
                CandidateResult::ReceiptUsed => Err(SyncErrorKind::ReceiptUsed),
                CandidateResult::ReceiptInvalid => Err(SyncErrorKind::ReceiptInvalid),
                result => Ok((candidate, result)),
            }
        }
        result => Ok((candidate, result)),
    }
}

/// Gives a create a fresh Mutation-Id, durably, before anything uses it. An
/// update has no Mutation-Id of its own and goes back unchanged.
fn rotate_create_identity(
    context: &mut PushContext<'_>,
    mut candidate: UploadCandidate,
) -> Result<UploadCandidate, SyncErrorKind> {
    let UploadTarget::Create(pending) = &candidate.target else {
        return Ok(candidate);
    };
    let rotated = PendingCreate {
        mutation_id: uuid::Uuid::now_v7().to_string(),
        ..pending.clone()
    };
    let name = candidate.file.name.clone();
    let previous = context
        .state
        .pending_creates
        .insert(name.clone(), rotated.clone());
    if let Err(error) = (context.save_checkpoint)(context.root, context.state) {
        // Not on disk, so not in memory either: the id the checkpoint holds
        // is still the one this note answers to.
        match previous {
            Some(previous) => context.state.pending_creates.insert(name, previous),
            None => context.state.pending_creates.remove(&name),
        };
        return Err(SyncErrorKind::Io(error));
    }
    candidate.target = UploadTarget::Create(rotated);
    Ok(candidate)
}
