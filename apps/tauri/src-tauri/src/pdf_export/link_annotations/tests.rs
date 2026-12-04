//! On WebKitGTK's own output: `webkitgtk-print.pdf` is `webkitgtk-print.md` exported by the
//! dev app (WebKitGTK 2.54.2, Skia/PDF m154, US Letter) with no links added, and `LINKS` is
//! what the editor's `printedLinks` answered for it. The word boxes are `pdftotext -bbox`'s
//! for the same file (top-left origin, page height 792).

use super::*;

const PDF: &[u8] = include_bytes!("webkitgtk-print.pdf");

const LINKS: &str = r#"[
 {"text":"bones are cool","url":"https://example.com","before":"s the docs before any link, and ","after":" here.\n"},
 {"text":"https://futo.org/notes","url":"https://futo.org/notes","before":"\nA bare address ","after":" sits in this sentence.\n"},
 {"text":"docs","url":"https://docs.example.com/one","before":"\nSee the ","after":" and then the docs again.\n"},
 {"text":"docs","url":"https://docs.example.com/two","before":"\nSee the docs and then the ","after":" again.\n"},
 {"text":"a deliberately long link label that is going to wrap across two lines of the printed page for sure","url":"https://wrap.example.com/long","before":"\nThis line leads into ","after":" and ends.\n"},
 {"text":"a","url":"https://short.example.com/a","before":"\nA cat sat; ","after":" single letter link, and this se"},
 {"text":"bold label","url":"https://bold.example.com","before":"\nMixed ","after":" too.\n"},
 {"text":"a link that sits right at the page boundary and wraps over onto the following page","url":"https://boundary.example.com/edge","before":"e, and then the words lead into ","after":" then text.\n"},
 {"text":"docs","url":"https://docs.example.com/three","before":"docs come up unlinked, then the ","after":" link.\n"},
 {"text":"list link","url":"https://list.example.com","before":"a list item with ","after":"\n"},
 {"text":"head link","url":"https://head.example.com","before":"\nHeading with ","after":"\n"},
 {"text":"after wiki","url":"https://wiki-neighbour.example.com","before":" then ","after":" text.\n"},
 {"text":"café","url":"https://example.com/café","before":"\nAccents: ","after":" too.\n"},
 {"text":"bones are cool","url":"https://example.com/again","before":"\nLast ","after":" at the end.\n"}
]"#;

/// Each annotation the fixture should get: page (1-based), address, and the `pdftotext -bbox`
/// box of the words it covers (their first word's `xMin`, last word's `xMax`, the line's
/// `yMin`/`yMax`).
const EXPECTED: &[(u32, &str, [f32; 4])] = &[
    (1, "https://example.com", [315.04, 404.997, 93.888, 115.202]),
    (
        1,
        "https://futo.org/notes",
        [143.645, 281.186, 132.315, 153.629],
    ),
    // Not the "docs" printed before the first link, on the same line as it (xMin 163.05).
    (
        1,
        "https://docs.example.com/one",
        [99.595, 130.733, 170.742, 192.056],
    ),
    (
        1,
        "https://docs.example.com/two",
        [210.366, 241.505, 170.742, 192.056],
    ),
    // Wrapped over two lines: "a deliberately … two lines" and "of the printed page for sure".
    (
        1,
        "https://wrap.example.com/long",
        [160.616, 548.559, 247.595, 268.909],
    ),
    (
        1,
        "https://wrap.example.com/long",
        [51.024, 215.208, 266.808, 288.122],
    ),
    // The lone "a", not the one in "cat" or "sat".
    (
        1,
        "https://short.example.com/a",
        [108.241, 115.568, 305.235, 326.549],
    ),
    (
        1,
        "https://bold.example.com",
        [89.245, 149.831, 362.875, 384.188],
    ),
    // From the foot of page 1 onto the top of page 2.
    (
        1,
        "https://boundary.example.com/edge",
        [249.523, 555.719, 708.714, 730.028],
    ),
    (
        2,
        "https://boundary.example.com/edge",
        [51.024, 224.072, 50.258, 71.572],
    ),
    // Not the unlinked "docs" earlier on its line (xMin 105.08).
    (
        2,
        "https://docs.example.com/three",
        [303.115, 334.254, 88.685, 109.999],
    ),
    (
        2,
        "https://list.example.com",
        [154.947, 194.706, 127.111, 148.425],
    ),
    (
        2,
        "https://head.example.com",
        [167.062, 242.909, 161.699, 191.005],
    ),
    (
        2,
        "https://wiki-neighbour.example.com",
        [139.425, 194.106, 211.97, 233.284],
    ),
    (
        2,
        "https://example.com/caf%C3%A9",
        [107.037, 134.448, 250.397, 271.711],
    ),
    (
        2,
        "https://example.com/again",
        [78.819, 168.776, 288.823, 310.137],
    ),
];

const PAGE_HEIGHT: f32 = 792.0;

fn links() -> Vec<PrintedLink> {
    serde_json::from_str(LINKS).unwrap()
}

/// Every link annotation in `pdf`, in page and `/Annots` order: page (1-based), URI, rect.
fn annotations_of(pdf: &[u8]) -> Vec<(u32, String, [f32; 4])> {
    let document = lopdf::Document::load_mem(pdf).unwrap();
    let mut found = Vec::new();
    for (number, page) in document.get_pages() {
        for annotation in document.get_page_annotations(page).unwrap() {
            assert_eq!(
                annotation.get(b"Subtype").unwrap().as_name().unwrap(),
                b"Link"
            );
            let border: Vec<f32> = annotation
                .get(b"Border")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_float().unwrap())
                .collect();
            assert_eq!(border, [0.0, 0.0, 0.0], "a link draws no border");
            let action = annotation.get(b"A").unwrap().as_dict().unwrap();
            assert_eq!(action.get(b"S").unwrap().as_name().unwrap(), b"URI");
            let uri = action.get(b"URI").unwrap().as_str().unwrap();
            let rect: Vec<f32> = annotation
                .get(b"Rect")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_float().unwrap())
                .collect();
            found.push((
                number,
                String::from_utf8(uri.to_vec()).unwrap(),
                [rect[0], rect[1], rect[2], rect[3]],
            ));
        }
    }
    found
}

#[test]
fn links_webkitgtk_output_where_each_link_is_printed() {
    assert!(annotations_of(PDF).is_empty(), "WebKitGTK writes no links");
    let (outcome, written) = annotated(PDF.to_vec(), &links()).unwrap();
    assert_eq!(
        outcome,
        Outcome {
            annotations: 16,
            linked: 14,
            unmatched: Vec::new(),
            already_linked: false,
        }
    );
    let written = written.unwrap();
    assert!(
        written.starts_with(PDF),
        "the links are appended: nothing WebKitGTK wrote changes"
    );

    let found = annotations_of(&written);
    let addresses: Vec<(u32, &str)> = found
        .iter()
        .map(|(page, uri, _)| (*page, uri.as_str()))
        .collect();
    let expected: Vec<(u32, &str)> = EXPECTED
        .iter()
        .map(|(page, uri, _)| (*page, *uri))
        .collect();
    assert_eq!(addresses, expected);

    for ((_, uri, rect), (_, _, [x_min, x_max, y_min, y_max])) in found.iter().zip(EXPECTED) {
        let [x0, y0, x1, y1] = *rect;
        // Across: from the first word's start to the last word's end.
        assert!(
            (x0 - x_min).abs() < 0.5 && (x1 - x_max).abs() < 0.5,
            "{uri}: {rect:?} spans {x_min}..{x_max}"
        );
        // Down: within the words' line box, and over most of it (pdftotext's box is the
        // font's whole ascent and descent; this one its glyphs').
        let (top, bottom) = (PAGE_HEIGHT - y1, PAGE_HEIGHT - y0);
        assert!(
            top >= y_min - 0.5 && bottom <= y_max + 0.5 && bottom - top > 0.55 * (y_max - y_min),
            "{uri}: {rect:?} covers {y_min}..{y_max} from the top"
        );
    }
}

#[test]
fn a_pdf_with_link_annotations_already_is_left_alone() {
    let (_, written) = annotated(PDF.to_vec(), &links()).unwrap();
    let (outcome, again) = annotated(written.unwrap(), &links()).unwrap();
    assert!(outcome.already_linked);
    assert_eq!(again, None);
}

#[test]
fn a_link_whose_text_is_not_printed_is_skipped_and_the_rest_still_link() {
    let mut links = links();
    links.insert(
        1,
        PrintedLink {
            text: "never printed".to_string(),
            url: "https://nowhere.example".to_string(),
            before: String::new(),
            after: String::new(),
        },
    );
    let (outcome, written) = annotated(PDF.to_vec(), &links).unwrap();
    assert_eq!(outcome.unmatched, [1], "its number, never its text");
    assert_eq!(outcome.linked, 14);
    assert_eq!(annotations_of(&written.unwrap()).len(), EXPECTED.len());
}

#[test]
fn the_file_is_rewritten_with_its_links_and_an_unreadable_one_is_kept() {
    let directory = std::env::temp_dir().join(format!(
        "futo-pdf-links-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    // Made here, never one already there: it is removed whole at the end.
    std::fs::create_dir(&directory).unwrap();
    let pdf = directory.join("note.pdf");
    std::fs::write(&pdf, PDF).unwrap();
    add_to_file(&pdf, &links());
    assert_eq!(
        annotations_of(&std::fs::read(&pdf).unwrap()).len(),
        EXPECTED.len()
    );

    let broken = directory.join("broken.pdf");
    std::fs::write(&broken, b"not a pdf").unwrap();
    add_to_file(&broken, &links());
    assert_eq!(std::fs::read(&broken).unwrap(), b"not a pdf");
    std::fs::remove_dir_all(&directory).unwrap();
}
