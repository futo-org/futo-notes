//! The markdown toolbar manifest: which items exist, their order and grouping, their
//! accessibility labels, their icons on every platform, and when they show. The one copy:
//! the native shells read it through the FFI and the desktop page through the WASM facade.
//! The editing behaviour behind each `Exec` item is not here: the shells dispatch the item's
//! id to a Rust editor session (or the desktop engine's command).

use serde::Serialize;

/// What tapping a toolbar item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToolbarAction {
    /// Run the editor command the item's id names.
    Exec,
    /// Ask the native shell for an image; it saves the bytes and inserts the image.
    PickImage { source: ImageSource },
    /// Blur the editor: drops the soft keyboard and hides the toolbar.
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum ImageSource {
    Camera,
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ToolbarItem {
    /// Stable id. For `Exec` items it is the command the shell dispatches.
    pub id: &'static str,
    /// The catalog key of the accessibility label (aria-label, accessibilityLabel,
    /// contentDescription): the same text on every platform.
    pub localization_path: &'static str,
    /// Visible text instead of an icon (the heading levels).
    pub text: Option<&'static str>,
    /// SF Symbol name (iOS).
    pub sf_symbol: &'static str,
    /// Material Symbols name (Android).
    pub material: &'static str,
    /// Shown only inside a list or quote (indentation).
    pub only_in_container: bool,
    pub action: ToolbarAction,
}

const fn exec(
    id: &'static str,
    localization_path: &'static str,
    sf_symbol: &'static str,
    material: &'static str,
) -> ToolbarItem {
    ToolbarItem {
        id,
        localization_path,
        text: None,
        sf_symbol,
        material,
        only_in_container: false,
        action: ToolbarAction::Exec,
    }
}

const fn heading(
    id: &'static str,
    localization_path: &'static str,
    text: &'static str,
) -> ToolbarItem {
    ToolbarItem {
        text: Some(text),
        ..exec(id, localization_path, "textformat.size", "format_h1")
    }
}

const fn in_container(item: ToolbarItem) -> ToolbarItem {
    ToolbarItem {
        only_in_container: true,
        ..item
    }
}

const fn pick_image(
    id: &'static str,
    localization_path: &'static str,
    sf_symbol: &'static str,
    material: &'static str,
    source: ImageSource,
) -> ToolbarItem {
    ToolbarItem {
        action: ToolbarAction::PickImage { source },
        ..exec(id, localization_path, sf_symbol, material)
    }
}

/// The scrollable toolbar body. Groups render with a separator between them; items render
/// in order.
pub const TOOLBAR_GROUPS: &[&[ToolbarItem]] = &[
    // QA-003: first, ahead of every formatting control. Their enabled state is whether the
    // history has a step to take, not the selection.
    &[
        exec(
            "undo",
            "editor.toolbar.undo",
            "arrow.uturn.backward",
            "undo",
        ),
        exec("redo", "editor.toolbar.redo", "arrow.uturn.forward", "redo"),
    ],
    &[
        exec("bold", "editor.toolbar.bold", "bold", "format_bold"),
        exec("italic", "editor.toolbar.italic", "italic", "format_italic"),
        exec(
            "strikethrough",
            "editor.toolbar.strikethrough",
            "strikethrough",
            "format_strikethrough",
        ),
        exec("link", "editor.toolbar.link", "link", "link"),
    ],
    &[
        heading("paragraph", "editor.toolbar.paragraph", "Text"),
        heading("heading-1", "editor.toolbar.headingOne", "H1"),
        heading("heading-2", "editor.toolbar.headingTwo", "H2"),
        heading("heading-3", "editor.toolbar.headingThree", "H3"),
        exec(
            "quote",
            "editor.toolbar.blockQuote",
            "text.quote",
            "format_quote",
        ),
        // QA-009: was missing on every mobile shell.
        exec(
            "code-block",
            "editor.toolbar.codeBlock",
            "chevron.left.forwardslash.chevron.right",
            "code",
        ),
    ],
    &[
        exec(
            "bullet-list",
            "editor.toolbar.bulletList",
            "list.bullet",
            "format_list_bulleted",
        ),
        exec(
            "ordered-list",
            "editor.toolbar.orderedList",
            "list.number",
            "format_list_numbered",
        ),
        exec(
            "task-list",
            "editor.toolbar.taskList",
            "checklist",
            "checklist",
        ),
        in_container(exec(
            "outdent",
            "editor.toolbar.outdent",
            "decrease.indent",
            "format_indent_decrease",
        )),
        in_container(exec(
            "indent",
            "editor.toolbar.indent",
            "increase.indent",
            "format_indent_increase",
        )),
    ],
    &[
        // An empty table of a header row and two body rows of three columns at the caret:
        // desktop's `/table` slash item.
        exec("table", "editor.toolbar.table", "tablecells", "table"),
        pick_image(
            "camera",
            "editor.toolbar.takePhoto",
            "camera",
            "photo_camera",
            ImageSource::Camera,
        ),
        pick_image(
            "image",
            "editor.toolbar.chooseFromLibrary",
            "photo",
            "image",
            ImageSource::Library,
        ),
    ],
];

/// The fixed (non-scrolling) collapse control at the toolbar's trailing edge.
pub const TOOLBAR_DISMISS: ToolbarItem = ToolbarItem {
    action: ToolbarAction::Dismiss,
    ..exec(
        "dismiss",
        "editor.toolbar.dismissKeyboard",
        "keyboard.chevron.compact.down",
        "keyboard_hide",
    )
};

/// The whole manifest, as the desktop page receives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(specta::Type))]
pub struct ToolbarManifest {
    pub groups: &'static [&'static [ToolbarItem]],
    pub dismiss: &'static ToolbarItem,
}

impl ToolbarManifest {
    pub const fn current() -> Self {
        Self {
            groups: TOOLBAR_GROUPS,
            dismiss: &TOOLBAR_DISMISS,
        }
    }
}

/// Every item: the groups in order, then dismiss.
pub fn toolbar_items() -> impl Iterator<Item = &'static ToolbarItem> {
    TOOLBAR_GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .chain(std::iter::once(&TOOLBAR_DISMISS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique() {
        let ids: Vec<_> = toolbar_items().map(|item| item.id).collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    }

    #[test]
    fn every_item_names_an_icon_for_every_renderer_and_a_catalog_label() {
        for item in toolbar_items() {
            assert!(!item.sf_symbol.is_empty(), "{}", item.id);
            assert!(!item.material.is_empty(), "{}", item.id);
            let key = item.localization_path.strip_prefix("editor.toolbar.");
            assert!(
                key.is_some_and(|key| key.starts_with(|c: char| c.is_ascii_lowercase())
                    && key.chars().all(|c| c.is_ascii_alphanumeric())),
                "{}: {}",
                item.id,
                item.localization_path
            );
        }
    }

    /// This is the toolbar on every app: a change here is a deliberate spec change
    /// (docs/spec/editor/markdown-toolbar.md).
    #[test]
    fn pins_the_toolbar_surface() {
        let surface: Vec<Vec<String>> = TOOLBAR_GROUPS
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|item| {
                        format!(
                            "{}{}",
                            item.id,
                            if item.only_in_container { "?" } else { "" }
                        )
                    })
                    .collect()
            })
            .collect();
        assert_eq!(
            surface,
            [
                &["undo", "redo"][..],
                &["bold", "italic", "strikethrough", "link"],
                &[
                    "paragraph",
                    "heading-1",
                    "heading-2",
                    "heading-3",
                    "quote",
                    "code-block"
                ],
                &[
                    "bullet-list",
                    "ordered-list",
                    "task-list",
                    "outdent?",
                    "indent?"
                ],
                &["table", "camera", "image"],
            ]
            .map(|group| group.iter().map(|id| id.to_string()).collect::<Vec<_>>())
        );
        assert_eq!(TOOLBAR_DISMISS.id, "dismiss");
        assert_eq!(TOOLBAR_DISMISS.action, ToolbarAction::Dismiss);
    }

    #[test]
    fn image_items_request_the_matching_picker_source() {
        let action = |id: &str| toolbar_items().find(|item| item.id == id).unwrap().action;
        assert_eq!(
            action("camera"),
            ToolbarAction::PickImage {
                source: ImageSource::Camera
            }
        );
        assert_eq!(
            action("image"),
            ToolbarAction::PickImage {
                source: ImageSource::Library
            }
        );
    }

    /// `toolbar_highlights` lights and dims items by id: every id it can name is in the
    /// manifest, so a renamed item cannot silently stop lighting or dimming.
    #[test]
    fn highlight_ids_are_manifest_ids() {
        use crate::{InlineFormat, ToolbarList, ToolbarState};
        let ids: HashSet<_> = toolbar_items().map(|item| item.id).collect();
        let nothing_allowed = ToolbarState {
            formats: vec![
                InlineFormat::Bold,
                InlineFormat::Italic,
                InlineFormat::Strike,
            ],
            heading: Some(0),
            heading_allowed: false,
            quote: true,
            quote_allowed: false,
            allowed: Vec::new(),
            list: None,
            code: false,
            mixed: false,
            inline_allowed: false,
            can_indent: false,
            can_outdent: false,
            can_undo: false,
            can_redo: false,
        };
        let mut states = vec![nothing_allowed.clone()];
        for list in [ToolbarList::Bullet, ToolbarList::Ordered, ToolbarList::Task] {
            states.push(ToolbarState {
                list: Some(list),
                ..nothing_allowed.clone()
            });
        }
        for heading in 0..=3 {
            states.push(ToolbarState {
                heading: Some(heading),
                quote: false,
                ..nothing_allowed.clone()
            });
        }
        states.push(ToolbarState {
            code: true,
            ..nothing_allowed.clone()
        });
        let mut named = HashSet::new();
        for state in &states {
            let highlights = super::super::toolbar_highlights(state);
            named.extend(highlights.active);
            named.extend(highlights.disabled);
        }
        assert!(
            named.len() >= 20,
            "the states should reach every id: {named:?}"
        );
        for id in named {
            assert!(
                ids.contains(id),
                "toolbar_highlights names `{id}`, not in the manifest"
            );
        }
    }

    #[test]
    fn serializes_in_the_camel_case_wire_shape() {
        let camera = toolbar_items().find(|item| item.id == "camera").unwrap();
        assert_eq!(
            serde_json::to_string(camera).unwrap(),
            r#"{"id":"camera","localizationPath":"editor.toolbar.takePhoto","text":null,"sfSymbol":"camera","material":"photo_camera","onlyInContainer":false,"action":{"kind":"pickImage","source":"camera"}}"#
        );
    }
}
