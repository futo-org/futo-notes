//! Linux: the clickable links WebKitGTK leaves out of its PDFs. WebKitGTK 2.54 writes PDFs
//! through Skia, whose graphics context never implements `setURLForRect` (WebKit bug 302265),
//! so no PDF it writes has a link annotation, not even for a plain `<a href>`. The page hands
//! over the links it printed, in document order (`PrintedLink`); this finds each one's text
//! among the PDF's positioned glyphs and adds a `/Link` annotation over it, one rect per
//! printed line, opening its address.
//!
//! The annotations are an incremental update appended to the file as WebKitGTK wrote it, so
//! nothing already drawn changes, and the file is replaced atomically. A PDF that already has
//! a link annotation is left alone: a WebKitGTK that writes them makes this a no-op. A link
//! whose text cannot be found where it belongs is skipped and its number logged (never its
//! text, the note's content); it never fails the export and never links another place.

mod glyphs;
mod matching;

use std::path::Path;

use lopdf::{Dictionary, IncrementalDocument, Object, ObjectId, StringFormat};

use super::PrintedLink;
use glyphs::Rect;

/// What one pass did, for the log.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Outcome {
    /// Annotations added (one per line a link's text is printed on).
    pub annotations: usize,
    /// Links whose text was found.
    pub linked: usize,
    /// The positions (in document order, from 0) of links that were not. Never their text:
    /// that is the note's content, and a bare link's text is its address, which can carry a
    /// private token, so it stays out of the log.
    pub unmatched: Vec<usize>,
    /// The engine wrote link annotations itself, so nothing was added.
    pub already_linked: bool,
}

/// Adds `links` to the PDF at `path` and logs what it did. Never fails the export: a PDF this
/// cannot read or write keeps the bytes WebKitGTK wrote.
pub(super) fn add_to_file(path: &Path, links: &[PrintedLink]) {
    if links.is_empty() {
        return;
    }
    let result = std::fs::read(path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| annotated(bytes, links))
        .and_then(|(outcome, bytes)| {
            if let Some(bytes) = bytes {
                futo_notes_core::files::write_atomic_bytes(path, &bytes)?;
            }
            Ok(outcome)
        });
    match result {
        Ok(outcome) => {
            if outcome.already_linked {
                futo_notes_core::log_to_stderr!(
                    "[pdf-export] the engine wrote link annotations itself; none added"
                );
            }
            if !outcome.unmatched.is_empty() {
                futo_notes_core::log_to_stderr!(
                    "[pdf-export] {} of {} links not found where they belong, left unlinked \
                     (link numbers {:?}, counted from 0 in document order)",
                    outcome.unmatched.len(),
                    links.len(),
                    outcome.unmatched
                );
            }
            if outcome.linked > 0 {
                futo_notes_core::log_to_stderr!(
                    "[pdf-export] linked {} of {} links ({} annotations)",
                    outcome.linked,
                    links.len(),
                    outcome.annotations
                );
            }
        }
        Err(error) => {
            futo_notes_core::log_to_stderr!("[pdf-export] links not added: {error}");
        }
    }
}

/// `pdf` with `links` annotated, as the bytes to write (`None`: leave the file as it is).
pub(super) fn annotated(
    pdf: Vec<u8>,
    links: &[PrintedLink],
) -> Result<(Outcome, Option<Vec<u8>>), String> {
    let mut update =
        IncrementalDocument::load_from(pdf.as_slice()).map_err(|error| error.to_string())?;
    let document = update.get_prev_documents();
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    if pages
        .iter()
        .any(|&page| has_link_annotation(document, page))
    {
        let outcome = Outcome {
            already_linked: true,
            ..Outcome::default()
        };
        return Ok((outcome, None));
    }

    let glyphs = glyphs::of_document(document, &pages);
    let matched = matching::find(&glyphs, links);
    let mut outcome = Outcome::default();
    let mut by_page: Vec<Vec<(Rect, &str)>> = vec![Vec::new(); pages.len()];
    for (index, (link, found)) in links.iter().zip(&matched).enumerate() {
        match found {
            Some(rects) => {
                outcome.linked += 1;
                for (page, rect) in rects {
                    by_page[*page].push((*rect, link.url.as_str()));
                }
            }
            None => outcome.unmatched.push(index),
        }
    }
    if outcome.linked == 0 {
        return Ok((outcome, None));
    }

    for (&page, annotations) in pages.iter().zip(&by_page) {
        if annotations.is_empty() {
            continue;
        }
        let ids = add_annotations(&mut update.new_document, annotations)?;
        outcome.annotations += ids.len();
        append_annotations(&mut update, page, ids)?;
    }
    let mut bytes = Vec::with_capacity(pdf.len() + 1024);
    update
        .save_to(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok((outcome, Some(bytes)))
}

/// Adds a link annotation per `(rect, url)` to `document`, answering references to them; a
/// document with no object number left is refused (lopdf's `add_object` would abort).
fn add_annotations(
    document: &mut lopdf::Document,
    annotations: &[(Rect, &str)],
) -> Result<Vec<Object>, String> {
    annotations
        .iter()
        .map(|(rect, url)| {
            document
                .try_add_object(link_annotation(*rect, url))
                .map(Object::Reference)
                .map_err(|error| error.to_string())
        })
        .collect()
}

fn has_link_annotation(document: &lopdf::Document, page: ObjectId) -> bool {
    let Ok(annotations) = document.get_page_annotations(page) else {
        return false;
    };
    annotations.iter().any(|annotation| {
        annotation
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|subtype| subtype == b"Link")
    })
}

/// A borderless link over `rect` that opens `url`.
fn link_annotation(rect: Rect, url: &str) -> Dictionary {
    let mut action = Dictionary::new();
    action.set("S", Object::Name(b"URI".to_vec()));
    action.set("URI", Object::String(uri_bytes(url), StringFormat::Literal));
    let mut annotation = Dictionary::new();
    annotation.set("Type", Object::Name(b"Annot".to_vec()));
    annotation.set("Subtype", Object::Name(b"Link".to_vec()));
    annotation.set(
        "Rect",
        Object::Array(
            [rect.x0, rect.y0, rect.x1, rect.y1]
                .into_iter()
                .map(Object::Real)
                .collect(),
        ),
    );
    // No border: the default is a 1pt box some viewers draw, and the page must look as printed.
    annotation.set("Border", Object::Array(vec![0.into(), 0.into(), 0.into()]));
    annotation.set("A", Object::Dictionary(action));
    annotation
}

/// A URI action's address is 7-bit ASCII (ISO 32000-1 12.6.4.7): bytes outside printable
/// ASCII are percent-encoded, as a browser sends them.
fn uri_bytes(url: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(url.len());
    for &byte in url.as_bytes() {
        if byte.is_ascii_graphic() {
            bytes.push(byte);
        } else {
            bytes.extend_from_slice(format!("%{byte:02X}").as_bytes());
        }
    }
    bytes
}

/// Appends `ids` to `page`'s `/Annots`, in the incremental update.
fn append_annotations(
    update: &mut IncrementalDocument,
    page: ObjectId,
    ids: Vec<Object>,
) -> Result<(), String> {
    update
        .opt_clone_object_to_new_document(page)
        .map_err(|error| error.to_string())?;
    let existing = update
        .new_document
        .get_dictionary(page)
        .map_err(|error| error.to_string())?
        .get(b"Annots")
        .ok()
        .cloned();
    let annotations = match existing {
        // An `/Annots` held by reference is updated where it is.
        Some(Object::Reference(id)) => {
            update
                .opt_clone_object_to_new_document(id)
                .map_err(|error| error.to_string())?;
            let array = update
                .new_document
                .get_object_mut(id)
                .and_then(Object::as_array_mut)
                .map_err(|error| error.to_string())?;
            array.extend(ids);
            return Ok(());
        }
        Some(Object::Array(mut array)) => {
            array.extend(ids);
            array
        }
        _ => ids,
    };
    update
        .new_document
        .get_dictionary_mut(page)
        .map_err(|error| error.to_string())?
        .set("Annots", Object::Array(annotations));
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod object_id_tests {
    use super::*;

    #[test]
    fn a_document_with_no_object_number_left_is_refused_not_aborted() {
        let mut document = lopdf::Document::with_version("1.7");
        document.max_id = u32::MAX;
        let rect = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 1.0,
            y1: 1.0,
        };
        let added = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            add_annotations(&mut document, &[(rect, "https://example.com")])
        }));
        assert!(matches!(added, Ok(Err(_))), "{added:?}");
    }
}
