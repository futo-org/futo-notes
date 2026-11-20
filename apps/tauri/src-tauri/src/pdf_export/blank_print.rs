//! Linux: a print WebKitGTK wrote without drawing anything. WebKitGTK spools each page in an
//! idle callback after the print's layout, and `LocalFrameView::paintContents` draws nothing
//! while the page still needs layout ("Not painting because render tree needs layout"): a
//! change to the page that lands in between gives a PDF with the right pages, each one empty.
//! The page waits for its own known causes before printing (every picture's load handled,
//! `pictureLoading.ts`); this catches the rest, so a blank print is retried or reported
//! instead of saved.

use std::path::Path;

use lopdf::content::Content;
use lopdf::Document;

/// The content operators that put something on the page: text, a painted path or shading,
/// an XObject (a form or an image), an inline image. State, clipping and path construction
/// alone draw nothing.
const DRAWING: &[&str] = &[
    "Tj", "TJ", "'", "\"", "S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "sh", "Do", "BI",
];

/// Whether every page of `pdf` draws nothing. A file this cannot read, or a page whose
/// content it cannot decode, counts as drawn: only a print known to be empty is flagged.
pub(super) fn draws_nothing(pdf: &[u8]) -> bool {
    let Ok(document) = Document::load_mem(pdf) else {
        return false;
    };
    let pages = document.get_pages();
    !pages.is_empty()
        && pages.values().all(|&page| {
            Content::decode(&document.get_page_content(page)).is_ok_and(|content| {
                !content
                    .operations
                    .iter()
                    .any(|operation| DRAWING.contains(&operation.operator.as_str()))
            })
        })
}

/// Whether the PDF just written at `path` is a blank print; a blank one is removed, so no
/// blank PDF is ever left where the person asked for theirs.
pub(super) fn remove_if_blank(path: &Path) -> Result<bool, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if !draws_nothing(&bytes) {
        return Ok(false);
    }
    std::fs::remove_file(path).map_err(|error| error.to_string())?;
    futo_notes_core::log_to_stderr!(
        "[pdf-export] WebKitGTK printed every page blank; the file was removed"
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WebKitGTK 2.54.2's blank print of a 3-section note with pictures: 5 pages, each content
    /// stream empty (`Length 0`).
    const BLANK: &[u8] = include_bytes!("blank_print/webkitgtk-blank.pdf");
    /// A printed note with text, links, a list and a heading (`webkitgtk-print.md`).
    const PRINTED: &[u8] = include_bytes!("link_annotations/webkitgtk-print.pdf");
    /// An empty note: one page holding only its title.
    const TITLE_ONLY: &[u8] = include_bytes!("blank_print/webkitgtk-title-only.pdf");

    #[test]
    fn a_print_with_nothing_drawn_on_any_page_is_blank() {
        assert_eq!(Document::load_mem(BLANK).unwrap().get_pages().len(), 5);
        assert!(draws_nothing(BLANK));
    }

    #[test]
    fn a_printed_note_is_not_blank() {
        assert!(!draws_nothing(PRINTED));
    }

    #[test]
    fn a_note_that_prints_only_its_title_is_not_blank() {
        assert_eq!(Document::load_mem(TITLE_ONLY).unwrap().get_pages().len(), 1);
        assert!(!draws_nothing(TITLE_ONLY));
    }

    #[test]
    fn a_file_that_is_not_a_pdf_is_not_called_blank() {
        assert!(!draws_nothing(b"not a pdf"));
    }

    #[test]
    fn a_blank_print_is_removed_and_a_drawn_one_kept() {
        let folder = std::env::temp_dir().join(format!("futo-blank-print-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let blank = folder.join("blank.pdf");
        let printed = folder.join("printed.pdf");
        std::fs::write(&blank, BLANK).unwrap();
        std::fs::write(&printed, PRINTED).unwrap();

        assert_eq!(remove_if_blank(&blank), Ok(true));
        assert!(!blank.exists());
        assert_eq!(remove_if_blank(&printed), Ok(false));
        assert_eq!(std::fs::read(&printed).unwrap(), PRINTED);

        std::fs::remove_dir_all(&folder).unwrap();
    }
}
