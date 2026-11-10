//! Turning the vault-relative part of a matched path into placeholders.

use super::text_matching::{continues_name, is_separator, is_separator_at, skip_separators};
use super::{FILE_PLACEHOLDER, FOLDER_PLACEHOLDER, LONGEST_KEPT_EXTENSION, NOTE_PLACEHOLDER};

#[derive(Clone, Copy)]
pub(super) enum PathKind {
    Note,
    Folder,
    Unknown,
}

/// `<folder>` for each folder segment; the last segment by `kind`. The
/// separators are kept as written (`/`, `\`, or an escaped `\\`).
pub(super) fn render_relative_path(relative: &str, kind: PathKind) -> String {
    let mut segments: Vec<&str> = Vec::new();
    let mut separators: Vec<&str> = Vec::new();
    let mut rest = relative;
    while let Some(start) = rest.find(is_separator) {
        let end = skip_separators(rest, start);
        segments.push(&rest[..start]);
        separators.push(&rest[start..end]);
        rest = &rest[end..];
    }
    let last = rest;
    let mut output = String::new();
    for (segment, separator) in segments.iter().zip(&separators) {
        if !segment.is_empty() {
            output.push_str(FOLDER_PLACEHOLDER);
        }
        output.push_str(separator);
    }
    if last.is_empty() {
        return output;
    }
    let extension = last
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| is_kept_extension(extension));
    match (kind, extension) {
        (PathKind::Folder, _) => output.push_str(FOLDER_PLACEHOLDER),
        (_, Some(extension)) if extension.eq_ignore_ascii_case("md") => {
            output.push_str(NOTE_PLACEHOLDER);
            output.push('.');
            output.push_str(extension);
        }
        (_, Some(extension)) => {
            output.push_str(FILE_PLACEHOLDER);
            output.push('.');
            output.push_str(extension);
        }
        (_, None) => output.push_str(FILE_PLACEHOLDER),
    }
    output
}

/// Every position in `text[from..]` right after a file extension — a `.`
/// plus up to eight ASCII letters or digits that the next character does
/// not continue — paired with that extension.
pub(super) fn extension_ends(text: &str, from: usize) -> Vec<(usize, &str)> {
    let mut ends = Vec::new();
    for (offset, character) in text[from..].char_indices() {
        if character != '.' {
            continue;
        }
        let extension_start = from + offset + 1;
        let extension_length = text[extension_start..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .count();
        let extension_end = extension_start + extension_length;
        let ends_here =
            !continues_name(text, extension_end) && !is_separator_at(text, extension_end);
        if (1..=LONGEST_KEPT_EXTENSION).contains(&extension_length) && ends_here {
            ends.push((extension_end, &text[extension_start..extension_end]));
        }
    }
    ends
}

pub(super) fn is_kept_extension(extension: &str) -> bool {
    (1..=LONGEST_KEPT_EXTENSION).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
}
