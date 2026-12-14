//! `chat_reply_links`: link spans in UTF-16 offsets, so Swift can use them as NSRanges.
use futo_notes_ffi::chat_reply_links;

#[test]
fn reply_link_offsets_are_utf16() {
    let text = "😀 é [[Projects/Plan|the plan]] then [[Notes]]";
    let links = chat_reply_links(text.to_owned());
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let shown: Vec<_> = links
        .iter()
        .map(|link| {
            let span = &utf16[link.start as usize..link.end as usize];
            (
                String::from_utf16(span).unwrap(),
                link.target.as_str(),
                link.label.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "[[Projects/Plan|the plan]]".to_owned(),
                "Projects/Plan",
                "the plan"
            ),
            ("[[Notes]]".to_owned(), "Notes", "Notes"),
        ]
    );
}
