//! `futo-notes-model` — the note domain.
//!
//! Single source of truth for deterministic note decisions: filenames, tags,
//! previews, images, IDs, and wikilinks. Durable vault behavior belongs to
//! `futo-notes-store`; this crate never reads or writes a user's note tree.
//!
//! Consumers: `futo-notes-store`, which is how Tauri desktop reaches these
//! rules — the desktop crate does not depend on this one directly — and native
//! iOS and Android via the UniFFI facade in `futo-notes-ffi`. UI code is
//! presentation only.
//!
//! The title rules (`sanitize_title`, `validate_title`, `collision_key`) live
//! here in [`title`]; `futo-notes-core` builds path safety on them. The crate
//! depends on no I/O or crypto, so it also compiles to wasm32: the desktop page
//! runs these exact rules through `futo-notes-rules-wasm`. The rule surface is
//! pinned by the reviewed goldens in `tests/conformance/*.json`
//! (`crates/futo-notes-model/tests/conformance.rs`).

pub mod filename;
pub mod note;
pub mod title;
pub use futo_notes_tags as tags;
pub use futo_notes_wikilinks as wikilinks;

pub use title::{
    collides_but_differs, collision_key, forbidden_title_characters, is_forbidden_title_character,
    is_valid_title, sanitize_title, strip_forbidden_title_characters, validate_title,
    FilenameIssue, FilenameIssueKind, FALLBACK_TITLE, MAX_FOLDER_DEPTH, MAX_TITLE_LENGTH,
};

pub use filename::{
    has_case_insensitive_sibling_collision, is_valid_folder_name, is_valid_folder_path,
    is_windows_reserved_name, path_depth, validate_folder_name, validate_folder_path,
};
pub use futo_notes_image::{is_image_filename, IMAGE_EXTENSIONS};
pub use note::{
    make_id, make_preview, make_rich_preview, note_tags, split_id, IMAGE_PLACEHOLDER, WELCOME_NOTE,
    WELCOME_NOTE_ID,
};
pub use tags::{
    extract_header_tag_block, extract_tags, is_valid_tag_name, normalize_tag_name, HeaderTagBlock,
    MAX_TAG_LENGTH,
};
pub use wikilinks::{
    extract_wikilinks, find_wikilinks, link_targets_naming, note_id_leaf, resolve_wikilink,
    rewrite_wikilinks, shortest_unique_suffix, WikilinkOccurrence,
};
