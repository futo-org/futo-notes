mod contract;
mod rules;
mod store;

pub use contract::{
    FlushDisposition, FlushDraftResult, MergedDraftResult, NoteBootstrap, NoteError, NoteMetadata,
    NoteMutation, NoteSnapshot, NoteSortKey, NoteSortOrder, SearchHit, SortDirection, UpsertedNote,
    VaultDestinationInspection, VaultMigrationFinalization, VaultMigrationOutcome,
};
pub use rules::{
    extract_tags, extract_wikilinks, forbidden_title_characters, image_extensions, make_id,
    make_preview, make_rich_preview, max_title_length, sanitize_title, split_id, validate_title,
    vault_image_path, NoteIdParts, TitleIssue,
};
pub(crate) use store::project_mutation;
pub use store::NoteStore;
