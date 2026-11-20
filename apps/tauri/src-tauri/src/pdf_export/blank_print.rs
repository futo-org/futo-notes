//! Linux: a print WebKitGTK wrote without drawing anything. WebKitGTK spools each page in an
//! idle callback after the print's layout, and `LocalFrameView::paintContents` draws nothing
//! while the page still needs layout ("Not painting because render tree needs layout"): a
//! change to the page that lands in between gives a PDF with the right pages, each one empty.
//! The page waits for its own known causes before printing (every picture's load handled,
//! `pictureLoading.ts`); this catches the rest, so a blank print is retried or reported
//! instead of saved. Output this cannot read fails the export: it is never called drawn.

use lopdf::content::{Content, Operation};
use lopdf::{Document, Object};

/// What a printed PDF holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Drawing {
    /// Not a PDF this can read, no page, or a page whose content cannot be decoded.
    Invalid(String),
    /// Every page draws nothing: a blank print.
    Blank,
    Drawn,
}

/// The content operators that put something on the page besides text: a painted path or
/// shading, an XObject (a form or an image), an inline image. State, clipping and path
/// construction alone draw nothing.
const PAINTING: &[&str] = &[
    "S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "sh", "Do", "BI",
];

pub(super) fn classify(pdf: &[u8]) -> Drawing {
    let document = match Document::load_mem(pdf) {
        Ok(document) => document,
        Err(error) => return Drawing::Invalid(error.to_string()),
    };
    let pages = document.get_pages();
    if pages.is_empty() {
        return Drawing::Invalid("the PDF has no page".into());
    }
    let mut drawn = false;
    for &page in pages.values() {
        match Content::decode(&document.get_page_content(page)) {
            Ok(content) => drawn |= content.operations.iter().any(draws),
            Err(error) => return Drawing::Invalid(error.to_string()),
        }
    }
    if drawn {
        Drawing::Drawn
    } else {
        Drawing::Blank
    }
}

/// Whether `operation` puts something on the page. A text operator draws only when it shows
/// at least one byte of text.
fn draws(operation: &Operation) -> bool {
    let shows = |operand: Option<&Object>| match operand {
        Some(Object::String(bytes, _)) => !bytes.is_empty(),
        Some(Object::Array(items)) => items
            .iter()
            .any(|item| matches!(item, Object::String(bytes, _) if !bytes.is_empty())),
        _ => false,
    };
    match operation.operator.as_str() {
        "Tj" | "TJ" | "'" => shows(operation.operands.first()),
        "\"" => shows(operation.operands.get(2)),
        operator => PAINTING.contains(&operator),
    }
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
        assert_eq!(classify(BLANK), Drawing::Blank);
    }

    #[test]
    fn a_printed_note_is_drawn() {
        assert_eq!(classify(PRINTED), Drawing::Drawn);
    }

    #[test]
    fn a_note_that_prints_only_its_title_is_drawn() {
        assert_eq!(Document::load_mem(TITLE_ONLY).unwrap().get_pages().len(), 1);
        assert_eq!(classify(TITLE_ONLY), Drawing::Drawn);
    }

    #[test]
    fn output_that_is_not_a_readable_pdf_with_pages_is_invalid() {
        assert!(matches!(classify(b"not a pdf"), Drawing::Invalid(_)));
        assert!(matches!(classify(b""), Drawing::Invalid(_)));
        assert!(matches!(classify(&no_pages()), Drawing::Invalid(_)));
    }

    #[test]
    fn text_operators_that_show_no_text_draw_nothing() {
        assert_eq!(
            classify(&one_page(
                "BT /F1 12 Tf () Tj [] TJ [() -20] TJ () ' 1 2 () \" ET"
            )),
            Drawing::Blank
        );
        assert_eq!(
            classify(&one_page("BT /F1 12 Tf (a) Tj ET")),
            Drawing::Drawn
        );
        assert_eq!(
            classify(&one_page("BT /F1 12 Tf [() -20 (a)] TJ ET")),
            Drawing::Drawn
        );
        assert_eq!(classify(&one_page("0 0 10 10 re f")), Drawing::Drawn);
    }

    /// A one-page PDF whose content stream is `content`.
    fn one_page(content: &str) -> Vec<u8> {
        document(Some(content))
    }

    fn no_pages() -> Vec<u8> {
        document(None)
    }

    fn document(content: Option<&str>) -> Vec<u8> {
        use lopdf::{dictionary, Stream};
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let kids: Vec<Object> = match content {
            Some(content) => {
                let content_id =
                    document.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
                vec![document
                    .add_object(dictionary! {
                        "Type" => "Page",
                        "Parent" => pages_id,
                        "Contents" => content_id,
                        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                    })
                    .into()]
            }
            None => Vec::new(),
        };
        let count = kids.len() as i64;
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => count,
            }),
        );
        let catalog_id =
            document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }
}
