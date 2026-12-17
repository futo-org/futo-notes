use futo_notes_store as store;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NoteSortKey {
    LastModified,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct NoteSortOrder {
    pub key: NoteSortKey,
    pub direction: SortDirection,
}

impl From<NoteSortOrder> for store::NoteSortOrder {
    fn from(order: NoteSortOrder) -> Self {
        Self {
            key: match order.key {
                NoteSortKey::LastModified => store::NoteSortKey::LastModified,
                NoteSortKey::Name => store::NoteSortKey::Name,
            },
            direction: match order.direction {
                SortDirection::Ascending => store::SortDirection::Ascending,
                SortDirection::Descending => store::SortDirection::Descending,
            },
        }
    }
}

#[derive(uniffi::Record)]
pub struct NoteMetadata {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub modified_ms: i64,
    pub preview: String,
    pub rich_preview: String,
    pub tags: Vec<String>,
}

impl From<store::NoteMetadata> for NoteMetadata {
    fn from(metadata: store::NoteMetadata) -> Self {
        Self {
            id: metadata.id,
            title: metadata.title,
            folder: metadata.folder,
            modified_ms: metadata.modified_ms,
            preview: metadata.preview,
            rich_preview: metadata.rich_preview,
            tags: metadata.tags,
        }
    }
}

#[derive(uniffi::Record)]
pub struct NoteSnapshot {
    pub notes: Vec<NoteMetadata>,
    pub folders: Vec<String>,
}

impl From<store::Snapshot> for NoteSnapshot {
    fn from(snapshot: store::Snapshot) -> Self {
        Self {
            notes: snapshot.notes.into_iter().map(Into::into).collect(),
            folders: snapshot.folders,
        }
    }
}

impl From<store::NoteRename> for crate::RenamePair {
    fn from(pair: store::NoteRename) -> Self {
        Self {
            from_id: pair.from,
            to_id: pair.to,
        }
    }
}

#[derive(uniffi::Record)]
pub struct UpsertedNote {
    pub note: NoteMetadata,
    pub position: u32,
}

impl From<store::UpsertedNote> for UpsertedNote {
    fn from(entry: store::UpsertedNote) -> Self {
        Self {
            note: entry.note.into(),
            position: entry.position,
        }
    }
}

#[derive(uniffi::Record)]
pub struct NoteMutation {
    pub upserted: Vec<UpsertedNote>,
    pub removed: Vec<String>,
    /// Renames this workflow performed, as the engine reported them. A shell
    /// follows these into an open editor; it never pairs `removed` with
    /// `upserted` itself.
    pub renamed: Vec<crate::RenamePair>,
    pub folders: Vec<String>,
    pub final_id: Option<String>,
    pub final_folder: Option<String>,
    /// Final ids of the notes whose body this workflow's backlink rewrite
    /// changed on disk (the renamed note's own self-link included).
    pub relinked: Vec<String>,
    /// The final note's body as the relink left it, present only when
    /// `final_id` is in `relinked`. An open editor holds the pre-relink text:
    /// it adopts this as its baseline so its next save is not read as a peer's
    /// edit and parked as a conflict copy.
    pub final_body: Option<String>,
    pub warnings: Vec<String>,
}

impl From<store::MutationResult> for NoteMutation {
    fn from(mutation: store::MutationResult) -> Self {
        Self {
            upserted: mutation.upserted.into_iter().map(Into::into).collect(),
            removed: mutation.removed,
            renamed: mutation.renamed.into_iter().map(Into::into).collect(),
            folders: mutation.folders,
            final_id: mutation.final_id,
            final_folder: mutation.final_folder,
            relinked: mutation.relinked,
            final_body: None,
            warnings: mutation.warnings,
        }
    }
}

#[derive(uniffi::Record)]
pub struct NoteBootstrap {
    pub snapshot: NoteSnapshot,
    pub seeded: u32,
    pub migrated: u32,
    pub warnings: Vec<String>,
}

impl From<store::BootstrapResult> for NoteBootstrap {
    fn from(bootstrap: store::BootstrapResult) -> Self {
        Self {
            snapshot: bootstrap.snapshot.into(),
            seeded: bootstrap.seeded,
            migrated: bootstrap.migrated,
            warnings: bootstrap.warnings,
        }
    }
}

#[derive(Debug, uniffi::Error, thiserror::Error)]
pub enum NoteError {
    #[error("{0}")]
    Io(String),
    /// A full reset removed what it could; `notes_left` notes are still in the
    /// vault (`None`: a folder left could not be read, so no count is exact).
    /// `reason`, not `message`, which collides with Kotlin's `Throwable.message`.
    #[error("full reset incomplete: {reason}")]
    ResetIncomplete {
        notes_left: Option<u32>,
        reason: String,
    },
    /// A dev build may not reset this folder: a production install owns it, or
    /// one around or inside it (`futo_notes_core::files::folder_owner`).
    /// Nothing was removed; `reason` says why, for the log.
    #[error("full reset refused: {reason}")]
    ResetRefused { reason: String },
    /// The notes folder is gone (deleted, its SD card out): the shell shows
    /// its missing-folder screen.
    #[error("{}", store::VAULT_ROOT_MISSING)]
    VaultRootMissing,
}

impl From<String> for NoteError {
    fn from(error: String) -> Self {
        if error == store::VAULT_ROOT_MISSING {
            Self::VaultRootMissing
        } else {
            Self::Io(error)
        }
    }
}

impl From<store::ResetError> for NoteError {
    fn from(error: store::ResetError) -> Self {
        match error {
            store::ResetError::Failed(reason) => Self::from(reason),
            store::ResetError::Refused(reason) => Self::ResetRefused { reason },
            store::ResetError::Incomplete { notes_left, reason } => Self::ResetIncomplete {
                notes_left: notes_left.map(|count| u32::try_from(count).unwrap_or(u32::MAX)),
                reason,
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum VaultMigrationStatus {
    Migrated,
    EmptySource,
    AlreadyAtDestination,
}

impl From<store::VaultMigrationStatus> for VaultMigrationStatus {
    fn from(status: store::VaultMigrationStatus) -> Self {
        match status {
            store::VaultMigrationStatus::Migrated => Self::Migrated,
            store::VaultMigrationStatus::EmptySource => Self::EmptySource,
            store::VaultMigrationStatus::AlreadyAtDestination => Self::AlreadyAtDestination,
        }
    }
}

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum VaultMigrationFinalization {
    Finalized,
    SourceRetained,
    DestinationChanged,
}

impl From<store::VaultMigrationFinalization> for VaultMigrationFinalization {
    fn from(finalization: store::VaultMigrationFinalization) -> Self {
        match finalization {
            store::VaultMigrationFinalization::Finalized => Self::Finalized,
            store::VaultMigrationFinalization::SourceRetained => Self::SourceRetained,
            store::VaultMigrationFinalization::DestinationChanged => Self::DestinationChanged,
        }
    }
}

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum VaultDestinationState {
    Empty,
    Occupied,
    Unusable,
    Nested,
}

impl From<store::VaultDestinationState> for VaultDestinationState {
    fn from(state: store::VaultDestinationState) -> Self {
        match state {
            store::VaultDestinationState::Empty => Self::Empty,
            store::VaultDestinationState::Occupied => Self::Occupied,
            store::VaultDestinationState::Unusable => Self::Unusable,
            store::VaultDestinationState::Nested => Self::Nested,
        }
    }
}

#[derive(uniffi::Record)]
pub struct VaultDestinationInspection {
    pub state: VaultDestinationState,
    pub notes: u32,
    pub folders: u32,
    pub last_modified_ms: u64,
}

impl From<store::VaultDestinationInspection> for VaultDestinationInspection {
    fn from(inspection: store::VaultDestinationInspection) -> Self {
        Self {
            state: inspection.state.into(),
            notes: inspection.notes,
            folders: inspection.folders,
            last_modified_ms: inspection.last_modified_ms,
        }
    }
}

#[derive(uniffi::Record)]
pub struct VaultMigrationOutcome {
    pub status: VaultMigrationStatus,
    pub files: u32,
}

impl From<store::VaultMigrationOutcome> for VaultMigrationOutcome {
    fn from(outcome: store::VaultMigrationOutcome) -> Self {
        Self {
            status: outcome.status.into(),
            files: outcome.files,
        }
    }
}

/// The single outcome of one draft flush (CONTEXT.md: flush disposition).
/// Shells render dispositions; they never decide them (ADR-0001).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FlushDisposition {
    Wrote,
    Converged,
    Recreated,
    ParkedConflict { parked_id: String },
}

impl From<store::FlushDisposition> for FlushDisposition {
    fn from(disposition: store::FlushDisposition) -> Self {
        match disposition {
            store::FlushDisposition::Wrote => Self::Wrote,
            store::FlushDisposition::Converged => Self::Converged,
            store::FlushDisposition::Recreated => Self::Recreated,
            store::FlushDisposition::ParkedConflict { parked_id } => {
                Self::ParkedConflict { parked_id }
            }
        }
    }
}

/// What a flush committed: one disposition plus the mutation to project
/// (absent when nothing changed on disk — converged, or a park that found
/// its copy already minted).
#[derive(uniffi::Record)]
pub struct FlushDraftResult {
    pub disposition: FlushDisposition,
    pub mutation: Option<NoteMutation>,
}

impl From<store::FlushDraftResult> for FlushDraftResult {
    fn from(result: store::FlushDraftResult) -> Self {
        Self {
            disposition: result.disposition.into(),
            mutation: result.mutation.map(Into::into),
        }
    }
}

/// Opt-in merge consumers adopt `source`, retaining their local history.
#[derive(uniffi::Record)]
pub struct MergedDraftResult {
    pub source: String,
    pub flush: FlushDraftResult,
}
impl From<store::MergedDraftResult> for MergedDraftResult {
    fn from(result: store::MergedDraftResult) -> Self {
        Self {
            source: result.source,
            flush: result.flush.into(),
        }
    }
}

#[derive(uniffi::Record)]
pub struct SearchHit {
    pub note_id: String,
    pub score: f64,
    pub source: String,
}

impl From<store::SearchHit> for SearchHit {
    fn from(hit: store::SearchHit) -> Self {
        Self {
            note_id: hit.note_id,
            score: hit.score as f64,
            source: hit.source,
        }
    }
}
