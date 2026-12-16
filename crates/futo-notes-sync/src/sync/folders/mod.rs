//! Folder records: one encrypted object per folder, so an empty folder, and a
//! folder's deletion, reach every device.
//!
//! A record's encrypted name is `<folder>/.futo-folder`; it is never a file on
//! disk. A client from before folder records classifies that name as "not a
//! syncable file" and skips it silently, so records are invisible to it.
//!
//! The rules, per cycle:
//! - **Adopt once.** Until a vault has read every record on the server
//!   (`FolderState::adopted`), nothing here reads a missing folder as a delete.
//!   Adoption creates each recorded folder that is missing here.
//! - **Push** compares the folders on disk with the recorded ones: a folder
//!   with no record gets one; a recorded folder gone from disk has every one of
//!   its records deleted.
//! - **Pull** creates the folder for each new record. A deleted record is
//!   applied after every note change in the same pull, deepest folder first,
//!   and removes the folder only when nothing but OS junk (`.DS_Store` and
//!   kin) is left in it. Anything else keeps it — a note a peer added, a file
//!   sync does not carry — and the next push records it again, so the folder
//!   comes back everywhere with that content in it.
//!
//! Folder records never move, park, merge or copy a file, so they can never
//! produce a conflict copy.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use futo_notes_core::files::{
    classify_incoming_sync_path, collision_key, vault_mutation_guard, IncomingSyncPath,
};

use crate::checkpoint::{require_folder_checkpoint, ConnectedState};
use crate::server::{Http, Mutation, Object};

use super::encrypted_note::encrypt;
use super::push::PushContext;
use super::transfer::download_executor::download_stage;
use super::vault_fs;
use super::{decision, FailureKind, PreWrite, SyncErrorKind, SyncFailure, SyncPhase, SyncSummary};

mod adopt;
mod disk;
mod names;
mod pull;
mod push;
#[cfg(test)]
mod tests;

pub(super) use adopt::adopt;
pub(super) use disk::filed_under_disk_directory;
pub(super) use disk::recover_interrupted_respells;
#[cfg(test)]
use disk::*;
use disk::{
    disk_folder_for, exact_folder_exists, is_local_folder, on_disk_spelling, remove_if_only_junk,
    respell, RemoveOutcome,
};
use names::record_name;
pub(super) use names::{is_recordable, parse_record_name, RecordName};
pub(super) use pull::{apply_record, apply_removals, removal_for, Removal};
pub(super) use push::push_folders;

/// The leaf a folder record's encrypted name ends in.
pub(super) const RECORD_LEAF: &str = ".futo-folder";
const RECORD_CONTENT: &str = "";

pub(super) mod reason {
    pub(in crate::sync) const NEW_LOCAL_FOLDER: &str = "folder_has_no_record";
    pub(in crate::sync) const LOCAL_FOLDER_GONE: &str = "recorded_folder_gone";
    pub(in crate::sync) const REMOTE_RECORD: &str = "remote_folder_record";
    pub(in crate::sync) const REMOTE_RECORD_DELETED: &str = "remote_folder_record_deleted";
    pub(in crate::sync) const FOLDER_HOLDS_CONTENT: &str = "folder_holds_content";
    pub(in crate::sync) const UNUSABLE_RECORD: &str = "unusable_folder_record";
    pub(in crate::sync) const NOT_A_FOLDER: &str = "path_is_not_a_folder";
}

pub(super) fn is_known_record(state: &ConnectedState, object_id: &str) -> bool {
    record_folder_of(state, object_id).is_some()
}

pub(super) fn record_folder_of(state: &ConnectedState, object_id: &str) -> Option<String> {
    state
        .folders
        .records
        .iter()
        .find(|(_, records)| records.contains_key(object_id))
        .map(|(folder, _)| folder.clone())
}

fn depth(folder: &str) -> usize {
    folder.matches('/').count()
}

fn local_failure(summary: &mut SyncSummary, folder: &str, reason: &'static str, error: String) {
    summary.decide_with(
        SyncPhase::Pull,
        folder,
        decision::FAILED,
        reason,
        error.clone(),
    );
    summary.failures.push(SyncFailure {
        filename: folder.to_owned(),
        kind: FailureKind::LocalApply,
        status_code: None,
        detail: Some(error),
    });
}
