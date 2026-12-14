package com.futo.notes.ui

import uniffi.futo_notes_ffi.ToolbarItemSpec
import uniffi.futo_notes_ffi.toolbarDismiss
import uniffi.futo_notes_ffi.toolbarGroups

/**
 * The markdown toolbar manifest, read once from Rust
 * (crates/futo-notes-editor/src/host/toolbar_manifest.rs): which items, in what order and
 * grouping, with which labels, icons and visibility. Every app renders this same list.
 */
object ToolbarSpec {
    /** The scrollable toolbar body; groups render with a separator between. */
    val groups: List<List<ToolbarItemSpec>> by lazy { toolbarGroups() }

    /** The fixed collapse control at the toolbar's trailing edge. */
    val dismiss: ToolbarItemSpec by lazy { toolbarDismiss() }
}
