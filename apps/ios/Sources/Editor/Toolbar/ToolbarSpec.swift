/// The markdown toolbar manifest, read once from Rust
/// (crates/futo-notes-editor/src/host/toolbar_manifest.rs): which items, in what order and
/// grouping, with which labels, icons and visibility. Every app renders this same list;
/// `ToolbarItemSpec` and `ToolbarItemAction` are the UniFFI records.
enum ToolbarSpec {
    /// The scrollable toolbar body; groups render with a separator between.
    static let groups: [[ToolbarItemSpec]] = toolbarGroups()
    /// The fixed collapse control at the toolbar's trailing edge.
    static let dismiss: ToolbarItemSpec = toolbarDismiss()
}

extension ToolbarItemSpec: Identifiable {}
