//! Whether a print is a PDF a reader can open, on every OS: the engine's success and a `%PDF-`
//! header say nothing about the rest of the file, and a truncated print must never replace a
//! readable PDF. The file is parsed as written and must have at least one page.

use lopdf::xref::XrefRecovery;
use lopdf::Document;

/// `pdf` parsed, or why it is not a readable PDF with a page.
pub(super) fn document(pdf: &[u8]) -> Result<Document, String> {
    let document = Document::load_mem(pdf).map_err(|error| error.to_string())?;
    // lopdf rebuilds a lost cross-reference table by scanning for objects, so a print cut short
    // still loads, with what survived of its pages. One the writer finished never needs that.
    if document.xref_recovery == Some(XrefRecovery::Reconstructed) {
        return Err("the PDF's cross-reference table is missing or damaged".into());
    }
    if document.get_pages().is_empty() {
        return Err("the PDF has no page".into());
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// A WebKitGTK print of a note (`link_annotations/webkitgtk-print.md`).
    const PRINTED: &[u8] = include_bytes!("link_annotations/webkitgtk-print.pdf");

    #[test]
    fn a_whole_print_is_readable() {
        assert!(!document(PRINTED).unwrap().get_pages().is_empty());
    }

    #[test]
    fn a_truncated_print_is_not_readable() {
        for cut in [5, 64, PRINTED.len() / 2, PRINTED.len() - 64] {
            let truncated = &PRINTED[..cut];
            assert!(truncated.starts_with(b"%PDF-"));
            assert!(
                document(truncated).is_err(),
                "cut at {cut} of {}",
                PRINTED.len()
            );
        }
    }

    #[test]
    fn output_that_is_not_a_pdf_with_a_page_is_not_readable() {
        assert!(document(b"").is_err());
        assert!(document(b"%PDF-1.7 the note just printed").is_err());
        let mut empty = Document::with_version("1.7");
        let pages = empty.add_object(dictionary! {
            "Type" => "Pages", "Kids" => Vec::<lopdf::Object>::new(), "Count" => 0,
        });
        let catalog = empty.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        empty.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        empty.save_to(&mut bytes).unwrap();
        assert!(document(&bytes).is_err());
    }
}
