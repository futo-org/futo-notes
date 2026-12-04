use futo_notes_editor::host::toolbar_highlights;
use futo_notes_editor::*;

fn state(source: &str, start: usize, end: usize) -> ToolbarState {
    let mut session = EditorSession::open(source);
    let rev = session.revision();
    session
        .select(
            rev,
            DisplayRange {
                start: DisplayOffset(start),
                end: DisplayOffset(end),
            },
        )
        .unwrap();
    session.toolbar_state()
}

#[test]
fn a_bold_word_in_a_heading_lights_both_and_dims_what_cannot_run() {
    let h = toolbar_highlights(&state("## **hi** there\n", 0, 2));
    assert_eq!(h.active, vec!["bold", "heading-2"]);
    assert!(h.disabled.contains(&"undo") && h.disabled.contains(&"indent"));
    assert!(!h.disabled.contains(&"bold"));
}

#[test]
fn plain_text_lights_paragraph_and_a_list_lights_its_kind() {
    assert_eq!(
        toolbar_highlights(&state("plain\n", 0, 0)).active,
        vec!["paragraph"]
    );
    assert_eq!(
        toolbar_highlights(&state("- item\n", 0, 0)).active,
        vec!["bullet-list"]
    );
}

#[test]
fn a_deep_heading_lights_no_block_control() {
    // The toolbar offers H1-H3 only, so H4-H6 have no control to light, and the line is not a paragraph.
    for source in ["#### four\n", "##### five\n", "###### six\n"] {
        let state = state(source, 0, 0);
        assert!(state.heading.is_some_and(|level| level >= 4), "{source}");
        assert_eq!(
            toolbar_highlights(&state).active,
            Vec::<&str>::new(),
            "{source}"
        );
    }
}

#[test]
fn code_dims_inline_formats() {
    let h = toolbar_highlights(&state("```\nx\n```\n", 0, 1));
    assert!(h.active.contains(&"code-block"));
    assert!(h.disabled.contains(&"bold"));
}

#[test]
fn a_command_the_engine_leaves_out_of_allowed_is_dimmed() {
    // In code only Code block acts (portable-core/block-commands.md); the block and picture items dim.
    let h = toolbar_highlights(&state("```\nx\n```\n", 0, 1));
    for id in [
        "heading-1",
        "heading-2",
        "heading-3",
        "quote",
        "bullet-list",
        "ordered-list",
        "task-list",
        "table",
        "camera",
        "image",
    ] {
        assert!(h.disabled.contains(&id), "{id} should dim in code");
    }
    assert!(!h.disabled.contains(&"code-block"));
    // In a paragraph every one of them acts.
    let plain = toolbar_highlights(&state("plain\n", 0, 0));
    for id in [
        "heading-1",
        "quote",
        "bullet-list",
        "code-block",
        "table",
        "image",
    ] {
        assert!(!plain.disabled.contains(&id), "{id} should be enabled");
    }
}
