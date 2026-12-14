//! The desktop page's note rules: futo-notes-model compiled to a small wasm32
//! module (`scripts/build-editor-wasm.mjs` writes it to `src/lib/rules/wasm/`).
//! `src/lib/rules.ts` instantiates it synchronously while the app's modules load,
//! so every caller gets these answers synchronously, the same answers the store
//! and the phones get. Names match the TypeScript API they replaced.
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

use futo_notes_model as model;

fn issues(list: Vec<model::FilenameIssue>) -> String {
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = maxTitleLength))]
pub fn max_title_length() -> usize {
    model::MAX_TITLE_LENGTH
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = maxFolderDepth))]
pub fn max_folder_depth() -> usize {
    model::MAX_FOLDER_DEPTH
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = fallbackTitle))]
pub fn fallback_title() -> String {
    model::FALLBACK_TITLE.to_owned()
}

/// JSON `[{kind, message}]`, `kind` in snake_case.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = validateTitle))]
pub fn validate_title(title: &str) -> String {
    issues(model::validate_title(title))
}

/// JSON `[{kind, message}]`, `kind` in snake_case.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = validateFolderName))]
pub fn validate_folder_name(name: &str) -> String {
    issues(model::validate_folder_name(name))
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = sanitizeTitle))]
pub fn sanitize_title(title: &str) -> String {
    model::sanitize_title(title)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = stripForbiddenTitleCharacters))]
pub fn strip_forbidden_title_characters(title: &str) -> String {
    model::strip_forbidden_title_characters(title)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = collisionKey))]
pub fn collision_key(name: &str) -> String {
    model::collision_key(name)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = hasCaseInsensitiveSiblingCollision))]
pub fn has_case_insensitive_sibling_collision(name: &str, siblings: Vec<String>) -> bool {
    model::has_case_insensitive_sibling_collision(name, &siblings)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = isValidTagName))]
pub fn is_valid_tag_name(name: &str) -> bool {
    model::is_valid_tag_name(name)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = normalizeTagName))]
pub fn normalize_tag_name(name: &str) -> String {
    model::normalize_tag_name(name)
}

/// A note's tag names, without `#`: the store's own list (`note_tags`).
#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = noteTags))]
pub fn note_tags(content: &str) -> Vec<String> {
    model::note_tags(content)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = makePreview))]
pub fn make_preview(content: &str) -> String {
    model::make_preview(content)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = imageExtensions))]
pub fn image_extensions() -> Vec<String> {
    model::IMAGE_EXTENSIONS
        .iter()
        .map(|extension| (*extension).to_owned())
        .collect()
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = isImageFilename))]
pub fn is_image_filename(filename: &str) -> bool {
    model::is_image_filename(filename)
}
